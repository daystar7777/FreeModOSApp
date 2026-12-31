//! SubCraft — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! subtitle, caption & short-form kinetic text editor.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod formats;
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
    if std::env::args().any(|a| a == "--schema") {
        let doc = engine::SubDocument::new();
        println!("{}", semantic::schema_json(&doc));
    }
}

#[cfg(test)]
mod tests {
    use alloc::{collections::BTreeSet, format, string::String};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
        SemanticOutcome, NID_APP_CTL, SCHEMA_JSON_MAX, ST_INTERACTIVE,
    };
    use studio_io::{FsBackend, MemoryFs};

    use crate::engine::{
        SubDocument, EXPORT_ASS_PATH, EXPORT_FFMPEG_PATH, EXPORT_SRT_PATH, EXPORT_VTT_PATH,
        MAX_UNDO,
    };
    use crate::formats::{
        export_ass, export_project_json, export_srt, export_vtt, parse_ass, parse_project_json,
        parse_srt, parse_vtt,
    };
    use crate::layout::{self, WIN_H, WIN_W};
    use crate::model::{
        active_word_index, format_ass_time, format_srt_time, format_vtt_time, parse_timestamp_ms,
        waveform_energy_at, AlignMode, AspectMode, CpsLevel, Cue, StylePreset,
    };
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_CUE,
        NID_ALIGN_BASE, NID_ASPECT_9_16, NID_CLEAR_SEARCH, NID_CUE_LIST, NID_CUE_ROW_BASE,
        NID_CUE_TEXT_INPUT, NID_DEL_CUE, NID_DUP_CUE, NID_END_PLUS, NID_EXPORT_ASS,
        NID_EXPORT_FFMPEG, NID_EXPORT_SRT, NID_EXPORT_VTT, NID_LOAD, NID_MERGE_CUE, NID_PATH_INPUT,
        NID_PLAY_PAUSE, NID_PRESET_BASE, NID_REDO, NID_SAVE, NID_SEARCH_INPUT, NID_SHIFT_MINUS,
        NID_SHIFT_PLUS, NID_SPLIT_CUE, NID_STAGE_PREVIEW, NID_START_MINUS, NID_TIMELINE,
        NID_TOGGLE_BOX, NID_TOGGLE_KARAOKE, NID_UNDO, NID_ZOOM_SLIDER,
    };

    #[test]
    fn showcase_opens_paused_on_10_bilingual_cues_with_cue_3_active() {
        let doc = SubDocument::new();
        assert!(!doc.playing, "must open PAUSED for <5ms startup/semantic responsiveness");
        assert_eq!(doc.cues.len(), 10, "showcase must have 10 bilingual cues");
        assert_eq!(doc.selected_cue, 2, "must open with Cue #3 (index 2) selected");
        assert_eq!(doc.cues.first().unwrap().start_ms, 200);
        assert_eq!(doc.cues.last().unwrap().end_ms, 32_000);
        assert!(doc.cues[2].contains_ms(doc.playhead_ms));
        assert!(doc.cues[2].text.contains("SubCraft"));
        assert!(doc.cues[2].text.contains('\n'));
        assert!(active_word_index(&doc.cues[2], doc.playhead_ms).is_some());
    }

    #[test]
    fn srt_roundtrip_preserves_multiline_korean_english_and_timestamps() {
        let doc = SubDocument::new();
        let srt = export_srt(&doc.cues);
        assert!(srt.contains("00:00:06,000 --> 00:00:09,400"));
        assert!(srt.contains("SubCraft로 쇼츠 자막 완성"));

        let parsed = parse_srt(&srt).expect("SRT parse must succeed");
        assert_eq!(parsed.len(), doc.cues.len());
        for (orig, back) in doc.cues.iter().zip(parsed.iter()) {
            assert_eq!(orig.start_ms, back.start_ms);
            assert_eq!(orig.end_ms, back.end_ms);
            assert_eq!(orig.text, back.text);
        }
    }

    #[test]
    fn ass_roundtrip_preserves_script_info_styles_speakers_and_commas() {
        let mut doc = SubDocument::new();
        doc.set_aspect(AspectMode::Shorts9x16);
        doc.set_preset(StylePreset::KaraokeCyan);
        doc.set_align(AlignMode::Top);
        let ass = export_ass(
            &doc.title,
            doc.aspect,
            doc.preset,
            doc.align,
            doc.show_box,
            &doc.cues,
        );
        assert!(ass.contains("[Script Info]"));
        assert!(ass.contains("PlayResX: 1080"));
        assert!(ass.contains("PlayResY: 1920"));
        assert!(ass.contains("[V4+ Styles]"));
        assert!(ass.contains("Style: Karaoke Cyan,"));
        assert!(ass.contains("[Events]"));
        assert!(ass.contains("Dialogue: 0,0:00:06.00,0:00:09.40,"));

        let parsed = parse_ass(&ass).expect("ASS parse must succeed");
        assert_eq!(parsed.len(), doc.cues.len());
        for (orig, back) in doc.cues.iter().zip(parsed.iter()) {
            // ASS uses centiseconds (10ms resolution); showcase cues are multiples of 100ms
            assert_eq!(orig.start_ms, back.start_ms);
            assert_eq!(orig.end_ms, back.end_ms);
            assert_eq!(orig.speaker, back.speaker);
            assert_eq!(orig.text, back.text);
        }
    }

    #[test]
    fn webvtt_roundtrip_handles_header_settings_and_multiline_cues() {
        let doc = SubDocument::new();
        let vtt = export_vtt(AlignMode::Center, &doc.cues);
        assert!(vtt.starts_with("WEBVTT\n"));
        assert!(vtt.contains("00:00:06.000 --> 00:00:09.400 align:center line:50%"));

        let parsed = parse_vtt(&vtt).expect("WebVTT parse must succeed");
        assert_eq!(parsed.len(), doc.cues.len());
        for (orig, back) in doc.cues.iter().zip(parsed.iter()) {
            assert_eq!(orig.start_ms, back.start_ms);
            assert_eq!(orig.end_ms, back.end_ms);
            assert_eq!(orig.text, back.text);
        }

        // Also test WebVTT MM:SS.mmm shorthand & NOTE block skipping
        let shorthand = "WEBVTT - Demo\n\nNOTE ignore me\n\n01:02.345 --> 01:05.000\nHello VTT\n";
        let sh_cues = parse_vtt(shorthand).expect("shorthand VTT parse must succeed");
        assert_eq!(sh_cues.len(), 1);
        assert_eq!(sh_cues[0].start_ms, 62_345);
        assert_eq!(sh_cues[0].end_ms, 65_000);
        assert_eq!(sh_cues[0].text, "Hello VTT");
    }

    #[test]
    fn native_project_json_roundtrip_is_lossless() {
        let mut doc = SubDocument::new();
        doc.set_aspect(AspectMode::Shorts9x16);
        doc.set_preset(StylePreset::CinemaYellow);
        doc.set_align(AlignMode::Center);
        doc.toggle_box();
        doc.set_active_cue_text("인용부호 \"테스트\" \\ 백슬래시\nSecond line");

        let snap = doc.to_project_data();
        let json = export_project_json(&snap);
        let back = parse_project_json(&json).expect(".sub.json parse must succeed");
        assert_eq!(snap, back);
    }

    #[test]
    fn cue_split_merge_shift_nudge_and_cps_readability_calculation() {
        let mut doc = SubDocument::new();
        assert_eq!(doc.cues.len(), 10);

        // Split Cue #3 (`6000..9400`, midpoint `7700`)
        assert!(doc.split_cue());
        assert_eq!(doc.cues.len(), 11);
        assert_eq!(doc.cues[2].start_ms, 6_000);
        assert_eq!(doc.cues[2].end_ms, 7_700);
        assert_eq!(doc.cues[3].start_ms, 7_700);
        assert_eq!(doc.cues[3].end_ms, 9_400);
        assert_eq!(doc.cues[2].text, "SubCraft로 쇼츠 자막 완성");
        assert_eq!(doc.cues[3].text, "Pro kinetic captions in seconds");

        // Merge back with next
        assert!(doc.merge_with_next());
        assert_eq!(doc.cues.len(), 10);
        assert_eq!(doc.cues[2].start_ms, 6_000);
        assert_eq!(doc.cues[2].end_ms, 9_400);
        assert!(doc.cues[2].text.contains('\n'));

        // Global shift +500ms and -500ms
        let orig_starts: alloc::vec::Vec<u32> = doc.cues.iter().map(|c| c.start_ms).collect();
        doc.shift_all(500);
        assert_eq!(doc.cues[0].start_ms, orig_starts[0] + 500);
        assert_eq!(doc.cues[2].start_ms, orig_starts[2] + 500);
        doc.shift_all(-500);
        assert_eq!(doc.cues[0].start_ms, orig_starts[0]);
        assert_eq!(doc.cues[2].start_ms, orig_starts[2]);

        // Start/End nudge ±100ms
        doc.nudge_start(100);
        assert_eq!(doc.cues[2].start_ms, 6_100);
        doc.nudge_end(-100);
        assert_eq!(doc.cues[2].end_ms, 9_300);

        // Pure integer CPS calculation & readability bands
        let slow = Cue::new(1, 0, 2_000, "A", "1234567890"); // 10 chars / 2s = 5.0 CPS
        assert_eq!(slow.cps_tenths(), 50);
        assert_eq!(slow.cps_level(), CpsLevel::Good);

        let fast = Cue::new(2, 0, 1_000, "A", "1234567890123456789"); // 19 chars / 1s = 19.0 CPS
        assert_eq!(fast.cps_tenths(), 190);
        assert_eq!(fast.cps_level(), CpsLevel::Fast);

        let too_fast = Cue::new(3, 0, 1_000, "A", "1234567890123456789012345"); // 25.0 CPS
        assert_eq!(too_fast.cps_tenths(), 250);
        assert_eq!(too_fast.cps_level(), CpsLevel::TooFast);

        // Timestamps & procedural waveform energy check
        assert_eq!(format_srt_time(3_723_456), "01:02:03,456");
        assert_eq!(format_vtt_time(3_723_456), "01:02:03.456");
        assert_eq!(format_ass_time(3_723_450), "1:02:03.45");
        assert_eq!(parse_timestamp_ms("01:02:03,456"), Some(3_723_456));
        let (speech_e, speech_cue) = waveform_energy_at(7_600, &doc.cues);
        let (gap_e, gap_cue) = waveform_energy_at(50, &doc.cues);
        assert_eq!(speech_cue, Some(2));
        assert_eq!(gap_cue, None);
        assert!(speech_e > gap_e, "waveform inside cue must exceed quiet gap floor");
    }

    #[test]
    fn undo_redo_stack_tracks_24_levels_cleanly() {
        let mut doc = SubDocument::new();
        assert!(!doc.can_undo());
        assert!(!doc.can_redo());

        // Push 26 edits (exceeding MAX_UNDO = 24)
        for i in 0..(MAX_UNDO + 2) {
            doc.set_active_cue_text(&alloc::format!("Edit step {i}"));
        }
        assert!(doc.can_undo());
        assert_eq!(doc.cues[2].text, alloc::format!("Edit step {}", MAX_UNDO + 1));

        let mut undo_steps = 0;
        while doc.undo() {
            undo_steps += 1;
        }
        assert_eq!(undo_steps, MAX_UNDO, "undo stack must retain exact MAX_UNDO (24) levels");
        assert!(doc.can_redo());

        let mut redo_steps = 0;
        while doc.redo() {
            redo_steps += 1;
        }
        assert_eq!(redo_steps, MAX_UNDO);
        assert_eq!(doc.cues[2].text, alloc::format!("Edit step {}", MAX_UNDO + 1));
    }

    #[test]
    fn memory_fs_save_load_and_all_industry_exports() {
        let mut doc = SubDocument::new();
        let mut fs = MemoryFs::new();

        // Save & reload `.sub.json`
        doc.set_aspect(AspectMode::Shorts9x16);
        doc.set_active_cue_text("저장 테스트\nSaved cue text");
        doc.save_project_to_fs(&mut fs).expect("save .sub.json");

        let mut doc2 = SubDocument::new();
        doc2.new_blank_project();
        assert_eq!(doc2.cues.len(), 1);
        doc2.file_path = doc.file_path.clone();
        doc2.load_from_fs(&fs).expect("load .sub.json");
        assert_eq!(doc2.cues.len(), 10);
        assert_eq!(doc2.aspect, AspectMode::Shorts9x16);
        assert_eq!(doc2.cues[2].text, "저장 테스트\nSaved cue text");

        // Export SRT, ASS, VTT, and FFmpeg burn-in script
        doc.export_srt_to_fs(&mut fs).expect("export srt");
        doc.export_ass_to_fs(&mut fs).expect("export ass");
        doc.export_vtt_to_fs(&mut fs).expect("export vtt");
        doc.export_ffmpeg_to_fs(&mut fs).expect("export ffmpeg");

        let srt_bytes = fs.read_file(EXPORT_SRT_PATH, 65536).expect("read srt");
        let ass_bytes = fs.read_file(EXPORT_ASS_PATH, 65536).expect("read ass");
        let vtt_bytes = fs.read_file(EXPORT_VTT_PATH, 65536).expect("read vtt");
        let sh_bytes = fs.read_file(EXPORT_FFMPEG_PATH, 65536).expect("read burnin sh");

        assert!(core::str::from_utf8(&srt_bytes).unwrap().contains("-->"));
        assert!(core::str::from_utf8(&ass_bytes).unwrap().contains("[V4+ Styles]"));
        assert!(core::str::from_utf8(&vtt_bytes).unwrap().starts_with("WEBVTT"));
        let sh_txt = core::str::from_utf8(&sh_bytes).unwrap();
        assert!(sh_txt.starts_with("#!/bin/sh"));
        assert!(sh_txt.contains("ffmpeg -y -i"));
        assert!(sh_txt.contains("1080:1920"));

        // Auto-detect loading exported .srt, .ass, .vtt directly
        for path in [EXPORT_SRT_PATH, EXPORT_ASS_PATH, EXPORT_VTT_PATH] {
            let mut loader = SubDocument::new();
            loader.file_path = String::from(path);
            loader.load_from_fs(&fs).expect("auto-detect load must succeed");
            assert_eq!(loader.cues.len(), 10);
        }
    }

    #[test]
    fn semantic_tree_invariants_and_interactive_state_transitions() {
        let mut doc = SubDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid(WIN_W, WIN_H);

        let total_nodes = tree.len();
        let interactive_count = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert!(total_nodes <= 96, "semantic tree must stay <= 96 nodes (got {total_nodes})");
        assert!(
            (35..=80).contains(&interactive_count),
            "interactive controls must be in 35..=80 (got {interactive_count})"
        );

        let mut ids = BTreeSet::new();
        for n in tree.nodes() {
            assert!(n.id != 0);
            assert!(ids.insert(n.id), "duplicate semantic node id {}", n.id);
        }

        // Verify stage frame rects stay strictly inside viewport for both aspects
        let f16 = layout::stage_frame_rect(AspectMode::Wide16x9);
        let f9 = layout::stage_frame_rect(AspectMode::Shorts9x16);
        assert!(f16.left >= layout::STAGE_VIEWPORT_RECT.left && f16.right <= layout::STAGE_VIEWPORT_RECT.right);
        assert!(f9.top >= layout::STAGE_VIEWPORT_RECT.top && f9.bottom <= layout::STAGE_VIEWPORT_RECT.bottom);

        // Interactive OP_SEMANTIC_ACT transitions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ASPECT_9_16, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.aspect, AspectMode::Shorts9x16);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PRESET_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, StylePreset::KaraokeCyan);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ALIGN_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.align, AlignMode::Top);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_BOX, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_box);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TOGGLE_KARAOKE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.karaoke_active);

        // Editable Textboxes via OP_SEMANTIC_ACT SetValue (Cue Text, Search, File Path)
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CUE_TEXT_INPUT,
                SemanticAction::SetValue("AI 시멘틱 편집 완료\nEdited via OP_SEMANTIC_ACT"),
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.cues[2].text.contains("AI 시멘틱 편집 완료"));

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_SEARCH_INPUT,
                SemanticAction::SetValue("FFmpeg"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices().len(), 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLEAR_SEARCH, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.filtered_indices().len(), 10);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/custom_demo.sub.json"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.file_path, "/home/custom_demo.sub.json");

        // Cue operations & Undo/Redo + Exports via semantic actions
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_ADD_CUE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cues.len(), 11);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DUP_CUE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cues.len(), 12);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_DEL_CUE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cues.len(), 11);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SPLIT_CUE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cues.len(), 12);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_MERGE_CUE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(doc.cues.len(), 11);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SHIFT_PLUS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SHIFT_MINUS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_START_MINUS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_END_PLUS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SRT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_ASS, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_VTT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_FFMPEG, SemanticAction::Invoke), SemanticOutcome::Ok);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE, SemanticAction::SetValue("12500")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.playhead_ms, 12_500);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CUE_ROW_BASE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_cue, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert!(doc.playing);

        // Tree remains completely valid under strict v3 invariants after all mutations
        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn all_semantic_rects_are_strictly_pairwise_non_overlapping() {
        let doc = SubDocument::new();
        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        let nodes = tree.nodes();
        assert_eq!(
            nodes.len(),
            60,
            "expected exact 60 semantic nodes (NID_APP_CTL + NID_CUE_LIST + NID_ZOOM_SLIDER + 55 controls + 2 labels)"
        );
        for i in 0..nodes.len() {
            for j in (i + 1)..nodes.len() {
                // Skip parent-child hierarchy (ScrollArea NID_CUE_LIST encloses its cue row ListItems)
                if nodes[i].parent_id == nodes[j].id || nodes[j].parent_id == nodes[i].id {
                    continue;
                }
                let a = nodes[i].rect;
                let b = nodes[j].rect;
                let inter = a.intersect(b);
                assert!(
                    inter.is_empty(),
                    "semantic nodes {} ('{}' {:?}) and {} ('{}' {:?}) overlap at {:?}",
                    nodes[i].id, nodes[i].label, a, nodes[j].id, nodes[j].label, b, inter
                );
            }
        }
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = SubDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(tree.find(NID_CUE_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_STAGE_PREVIEW).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_ZOOM_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_TIMELINE).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_CUE_ROW_BASE).unwrap().parent_id, NID_CUE_LIST);

        // Command surface on NID_APP_CTL
        for cmd in [
            "stage.aspect 9:16",
            "stage.preset karaoke",
            "stage.align top",
            "stage.box off",
            "stage.karaoke off",
            "cue.select 1",
            "cue.select next",
            "cue.text Line1\\nLine2",
            "cue.speaker Director",
            "cue.nudge_start +100",
            "cue.nudge_end -100",
            "cue.shift +500",
            "cue.shift -500",
            "cue.add",
            "cue.duplicate",
            "cue.split",
            "cue.merge",
            "cue.delete",
            "search SubCraft",
            "search clear",
            "scroll down",
            "scroll top",
            "play on",
            "play off",
            "seek 12500",
            "seek +500",
            "seek start",
            "seek end",
            "zoom +1",
            "zoom max",
            "zoom min",
            "project.path /home/cmd_test.sub.json",
            "project.save",
            "project.load",
            "export.srt",
            "export.ass",
            "export.vtt",
            "export.ffmpeg",
            "undo",
            "redo",
            "project.new",
            "project.demo",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::SetValue("stage.aspect 9:16"),
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.aspect, AspectMode::Shorts9x16);

        // Scroll & Adjust & Focus actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CUE_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(doc.list_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CUE_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.list_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_SLIDER, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.timeline_zoom, 3);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_SLIDER, SemanticAction::Adjust("min")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.timeline_zoom, 1);

        let before_ph = doc.playhead_ms;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE, SemanticAction::Adjust("+500")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.playhead_ms, before_ph + 500);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE, SemanticAction::Scroll("left")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.playhead_ms, before_ph);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CUE_TEXT_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.focus, crate::model::FocusField::CueText);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE_PREVIEW, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.focus, crate::model::FocusField::None);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "bogus_verb", "cue.select 999", "stage.aspect 4:3", "stage.preset 99", "zoom bogus"] {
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
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut doc = SubDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty(), "startup app.start event must be logged");

        let tree = build_semantic_tree(&doc);
        let mut log = core::mem::replace(&mut doc.sem_log, app_semantic::SemanticLogger::new("subcraft"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("stage.preset cinema")),
            &mut log,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.preset, StylePreset::CinemaYellow);
        assert_eq!(log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(log.last().unwrap().verb, "command");
        assert_eq!(log.last().unwrap().target, "SubCraft Control");

        assert_logger_bounded_and_redacted(&mut log);
    }

    #[test]
    fn semantic_schema_json_valid_bounded_and_synced() {
        let doc = SubDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"subcraft\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&SubDocument::new())"
        );
    }

    #[test]
    fn timeline_hit_testing_zoom_scrubbing_and_playback_loop() {
        let mut doc = SubDocument::new();
        let (vs, vd) = doc.timeline_window();
        assert_eq!((vs, vd), (0, 32_000));

        // Clicking midpoint of waveform scrubs to ~16_000ms (Cue #6)
        let mid_x = layout::timeline_ms_to_x(16_500, vs, vd);
        let hit = layout::hit_ui(
            mid_x,
            layout::waveform_rect().top + 10,
            doc.visible_filtered_slice().len(),
            &doc.cues,
            vs,
            vd,
        );
        assert_eq!(hit, Some(layout::UiTarget::WaveformScrub));
        let scrubbed_ms = layout::timeline_x_to_ms(mid_x, vs, vd);
        assert!((16_400..=16_600).contains(&scrubbed_ms));
        doc.seek_ms(scrubbed_ms);
        assert_eq!(doc.selected_cue, 5);

        // Clicking Cue #3 timeline block hits TimelineCueBlock(2)
        let b3 = layout::cue_block_rect(&doc.cues[2], vs, vd).expect("cue 3 visible");
        let bhit = layout::hit_ui(
            b3.left + b3.width() / 2,
            b3.top + b3.height() / 2,
            doc.visible_filtered_slice().len(),
            &doc.cues,
            vs,
            vd,
        );
        assert_eq!(bhit, Some(layout::UiTarget::TimelineCueBlock(2)));

        // Timeline zoom narrows window centered on playhead
        doc.adjust_timeline_zoom(1);
        let (_, vd2) = doc.timeline_window();
        assert_eq!(vd2, 16_000);

        // Playback steps forward and wraps cleanly at total duration
        doc.toggle_play();
        doc.playhead_ms = 31_990;
        assert!(doc.step_playback(33));
        assert_eq!(doc.playhead_ms, 0);
    }

    #[test]
    fn bilingual_search_filter_handles_korean_and_case_insensitive_english() {
        let mut doc = SubDocument::new();
        doc.set_search_query("쇼츠");
        let ko_matches = doc.filtered_indices();
        assert_eq!(ko_matches.len(), 2); // Cues #3 and #4

        doc.set_search_query("waveform");
        let en_matches = doc.filtered_indices();
        assert_eq!(en_matches, alloc::vec![4]); // Cue #5

        doc.set_search_query("NARRATOR");
        let spk_matches = doc.filtered_indices();
        assert_eq!(spk_matches, alloc::vec![2, 7]); // Cues #3 and #8

        doc.clear_search();
        assert_eq!(doc.filtered_indices().len(), 10);
    }
}
