//! ReelStudio — 100% original MIT-licensed native FreeModOS `uitk` Rust
//! 9:16 vertical short-form video creator (CapCut / Shorts / Reels / TikTok style).
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![cfg_attr(not(target_os = "none"), allow(dead_code))]
#![deny(clippy::float_arithmetic)]

extern crate alloc;

mod engine;
mod export;
mod layout;
mod model;
mod render;
mod semantic;
mod showcase;
#[cfg(target_os = "none")]
mod ui;

#[cfg(target_os = "none")]
userlib::entry!(ui::run_main);

#[cfg(not(target_os = "none"))]
fn main() {
    if std::env::args().any(|a| a == "--print-schema") {
        let doc = engine::ReelDocument::new();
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
    use studio_io::{decode_image, FsBackend, MemoryFs, RgbaImage};

    use crate::engine::{ReelDocument, MAX_UNDO};
    use crate::export::{GIF_EXPORT_H, GIF_EXPORT_W, PNG_EXPORT_H, PNG_EXPORT_W};
    use crate::layout::{self, UiTarget, WIN_H, WIN_W};
    use crate::model::{
        beat_ms, snap_ms_to_beat, BPM_PRESETS, ColorLook, ReframePreset, SafeZone, TitlePosition,
        TitleTemplate, EXPORT_FFMPEG_PATH, EXPORT_GIF_PATH, EXPORT_PNG_PATH, EXPORT_SRT_PATH,
    };
    use crate::render::{compute_crop_window, render_crop_minimap, render_vertical_frame};
    use crate::semantic::{
        build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_BEAT_SNAP,
        NID_BPM_BASE, NID_CAPTION_INPUT, NID_CLIPS_TRACK, NID_CLIP_BASE, NID_EXPORT_FFMPEG,
        NID_EXPORT_GIF, NID_EXPORT_PNG, NID_EXPORT_SRT, NID_HOOK_INPUT, NID_LOAD, NID_LOOK_BASE,
        NID_NEW, NID_PAN_X_DEC, NID_PAN_X_INC, NID_PAN_X_SLIDER, NID_PAN_Y_DEC, NID_PAN_Y_INC,
        NID_PAN_Y_SLIDER, NID_PATH_INPUT, NID_PLAY_PAUSE, NID_POSITION_BASE, NID_REDO,
        NID_REFRAME_BASE, NID_RELOAD_DEMO, NID_SAFE_BASE, NID_SAVE, NID_SNAP_CUT, NID_STAGE,
        NID_TEMPLATE_BASE, NID_TIMELINE_RULER, NID_TL_ADD, NID_TL_DEL, NID_TL_DUP, NID_TL_NEXT,
        NID_TL_PREV, NID_TL_TRIM_LONGER, NID_TL_TRIM_SHORTER, NID_UNDO, NID_ZOOM_DEC,
        NID_ZOOM_INC, NID_ZOOM_SLIDER,
    };
    use crate::showcase::SHOWCASE_TITLE;

    #[test]
    fn showcase_initializes_paused_4_scenes_shorts_safe_128_bpm() {
        let doc = ReelDocument::new();
        assert_eq!(doc.project.title, SHOWCASE_TITLE);
        assert_eq!(doc.project.clips.len(), 4);
        assert!(!doc.playing, "must open paused for <5ms startup/semantic response");
        assert_eq!(doc.project.safe_zone, SafeZone::YouTubeShorts);
        assert_eq!(doc.project.bpm, 128);
        assert!(doc.project.beat_snap);
        assert_eq!(doc.active_clip, 0);
        assert_eq!(doc.playhead_ms, 600);

        for (i, clip) in doc.project.clips.iter().enumerate() {
            assert!(!clip.hook_text.is_empty(), "clip {i} must have hook headline");
            assert!(!clip.caption_text.is_empty(), "clip {i} must have caption");
            assert!(clip.duration_ms >= 1500, "clip {i} duration must be substantial");
        }

        // All 4 scenes must render visually distinct 9:16 vertical frames
        let frames: alloc::vec::Vec<RgbaImage> = doc
            .project
            .clips
            .iter()
            .map(|c| render_vertical_frame(c, 400, 90, 160, false))
            .collect();
        for i in 0..frames.len() {
            for j in (i + 1)..frames.len() {
                assert_ne!(
                    frames[i].pixels, frames[j].pixels,
                    "scene {i} and scene {j} must be visually distinct"
                );
            }
        }
    }

    #[test]
    fn reframe_16x9_to_9x16_pan_zoom_pan_track_and_color_looks() {
        let mut doc = ReelDocument::new();
        let clip = doc.active_mut();
        clip.reframe = ReframePreset::AutoCenter;
        clip.pan_x = 0;
        clip.pan_y = 0;
        clip.zoom_pct = 100;

        // Exact 9:16 crop inside 16000x9000 at 100% zoom
        let c100 = compute_crop_window(clip, 500);
        assert_eq!(c100.h, 9000);
        assert_eq!(c100.w, 5062);
        assert_eq!(c100.y, 0);

        // Zooming to 200% halves crop width & height
        clip.zoom_pct = 200;
        let c200 = compute_crop_window(clip, 500);
        assert_eq!(c200.h, 4500);
        assert_eq!(c200.w, 2531);

        // Horizontal pan moves crop window cleanly left and right
        clip.pan_x = -100;
        let left_crop = compute_crop_window(clip, 500);
        clip.pan_x = 100;
        let right_crop = compute_crop_window(clip, 500);
        assert_eq!(left_crop.x, 0);
        assert!(right_crop.x > left_crop.x + 8000);

        // Vertical pan shifts crop y even at 100% zoom via smooth headroom
        clip.zoom_pct = 100;
        clip.pan_x = 0;
        clip.pan_y = -40;
        let up_crop = compute_crop_window(clip, 500);
        clip.pan_y = 40;
        let down_crop = compute_crop_window(clip, 500);
        assert!(down_crop.y > up_crop.y);

        // Pan-Track sweeps horizontally across clip progress 0..1000
        clip.reframe = ReframePreset::PanTrack;
        clip.pan_x = 0;
        clip.pan_y = 0;
        clip.zoom_pct = 120;
        let track_start = compute_crop_window(clip, 0);
        let track_end = compute_crop_window(clip, 1000);
        assert!(track_end.x > track_start.x + 1500);

        // Rendered frames differ across reframe pan and across all 5 color looks
        let f_start = render_vertical_frame(clip, 0, 90, 160, false);
        let f_end = render_vertical_frame(clip, 1000, 90, 160, false);
        assert_ne!(f_start.pixels, f_end.pixels);

        let mm = render_crop_minimap(clip, 500, 96, 54);
        assert_eq!((mm.width, mm.height), (96, 54));
        // Cyan border pixel must be present in minimap
        let cyan = RgbaImage::pack(56, 232, 255, 255);
        assert!(mm.pixels.contains(&cyan), "crop minimap must outline active 9:16 crop window");

        // All 5 Color Look filters produce distinct output & B&W is strictly grayscale
        let mut look_frames = alloc::vec::Vec::new();
        for look in ColorLook::ALL {
            clip.look = look;
            let img = render_vertical_frame(clip, 500, 72, 128, false);
            if look == ColorLook::HighContrastBw {
                for &px in &img.pixels {
                    let (r, g, b, _) = RgbaImage::unpack(px);
                    assert_eq!(r, g);
                    assert_eq!(g, b);
                }
            }
            look_frames.push(img);
        }
        for i in 0..look_frames.len() {
            for j in (i + 1)..look_frames.len() {
                assert_ne!(look_frames[i].pixels, look_frames[j].pixels);
            }
        }
    }

    #[test]
    fn safe_zone_modes_templates_positions_and_baked_overlays() {
        let mut doc = ReelDocument::new();
        for sz in SafeZone::ALL {
            doc.set_safe_zone(sz);
            assert_eq!(doc.project.safe_zone, sz);
        }
        for tpl in TitleTemplate::ALL {
            doc.set_title_template(tpl);
            assert_eq!(doc.active().template, tpl);
        }
        for pos in TitlePosition::ALL {
            doc.set_title_position(pos);
            assert_eq!(doc.active().position, pos);
        }

        let raw_img = render_vertical_frame(doc.active(), 400, 144, 256, false);
        let baked_img = render_vertical_frame(doc.active(), 400, 144, 256, true);
        assert_ne!(
            raw_img.pixels, baked_img.pixels,
            "baked Hook Headline & Caption overlay must visibly render onto exported frame"
        );
    }

    #[test]
    fn beat_sync_snapping_clip_crud_playback_and_24_level_undo_redo() {
        let mut doc = ReelDocument::new();

        // Check BPM beat grid math across 110 / 128 / 140 BPM
        assert_eq!(BPM_PRESETS, [110, 128, 140]);
        assert_eq!(beat_ms(110), 545);
        assert_eq!(beat_ms(128), 469);
        assert_eq!(beat_ms(140), 429);
        assert_eq!(snap_ms_to_beat(1900, 128, 1), 469 * 4);

        // Trim honors beat-snap when ON
        doc.set_bpm(140);
        let b140 = beat_ms(140);
        doc.snap_active_clip_to_beat();
        let aligned = doc.active().duration_ms;
        assert_eq!(aligned % b140, 0);
        doc.trim_active_clip(1);
        assert_eq!(doc.active().duration_ms, aligned + b140);

        // Trim uses 250ms free step when beat-snap is OFF
        doc.toggle_beat_snap();
        assert!(!doc.project.beat_snap);
        let before_free = doc.active().duration_ms;
        doc.trim_active_clip(-1);
        assert_eq!(doc.active().duration_ms, before_free - 250);

        // Clip Add / Duplicate / Delete
        let n0 = doc.project.clips.len();
        doc.add_clip();
        assert_eq!(doc.project.clips.len(), n0 + 1);
        doc.duplicate_active_clip();
        assert_eq!(doc.project.clips.len(), n0 + 2);
        doc.delete_active_clip();
        assert_eq!(doc.project.clips.len(), n0 + 1);

        // Playback steps and loops seamlessly
        doc.jump_to_start();
        doc.toggle_play();
        assert!(doc.playing);
        let total = doc.project.total_duration_ms();
        assert!(doc.step_playback(500));
        assert_eq!(doc.playhead_ms, 500);
        assert!(doc.step_playback(total));
        assert_eq!(doc.playhead_ms, 500);

        // Non-loop playback stops at end
        doc.toggle_loop();
        assert!(doc.step_playback(total * 2));
        assert!(!doc.playing);
        assert_eq!(doc.playhead_ms, total - 1);

        // 24-level Undo / Redo cap verification
        let mut udoc = ReelDocument::new();
        for step in 0..30 {
            udoc.set_pan_x(-90 + step * 5);
        }
        let mut undone = 0usize;
        while udoc.undo() {
            undone += 1;
        }
        assert_eq!(undone, MAX_UNDO, "undo stack must retain exactly 24 levels");
        let mut redone = 0usize;
        while udoc.redo() {
            redone += 1;
        }
        assert_eq!(redone, MAX_UNDO, "redo stack must replay all 24 undone states");
    }

    #[test]
    fn exports_gif89a_png_srt_ffmpeg_and_reel_json_roundtrip_via_memory_fs() {
        let mut doc = ReelDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Animated GIF89a Preview (/home/reel_preview.gif)
        let gif_len = doc.export_gif_to_fs(&mut fs).expect("GIF export");
        let gif = fs.read_file(EXPORT_GIF_PATH, 4 * 1024 * 1024).unwrap();
        assert_eq!(gif.len(), gif_len);
        assert!(gif.starts_with(b"GIF89a"), "must be valid GIF89a header");
        assert_eq!(*gif.last().unwrap(), 0x3B, "must end with GIF trailer");
        assert!(
            gif.windows(11).any(|w| w == b"NETSCAPE2.0"),
            "animated GIF must embed NETSCAPE2.0 loop block"
        );
        // Check logical screen dimensions match 144x256 (exact 9:16)
        assert_eq!(u16::from_le_bytes([gif[6], gif[7]]), GIF_EXPORT_W as u16);
        assert_eq!(u16::from_le_bytes([gif[8], gif[9]]), GIF_EXPORT_H as u16);
        assert!(gif.len() > 4096, "multi-frame animated GIF must be substantive");

        // 2. Cover Poster PNG (/home/reel_cover.png)
        let png_len = doc.export_cover_png_to_fs(&mut fs).expect("PNG export");
        let png = fs.read_file(EXPORT_PNG_PATH, 4 * 1024 * 1024).unwrap();
        assert_eq!(png.len(), png_len);
        let decoded = decode_image(&png).expect("PNG must decode cleanly");
        assert_eq!((decoded.width, decoded.height), (PNG_EXPORT_W, PNG_EXPORT_H));

        // 3. Synchronized .srt Captions (/home/reel_captions.srt)
        doc.export_srt_to_fs(&mut fs).expect("SRT export");
        let srt_bytes = fs.read_file(EXPORT_SRT_PATH, 64 * 1024).unwrap();
        let srt = core::str::from_utf8(&srt_bytes).unwrap();
        assert!(srt.contains("1\n00:00:00,000 --> "));
        assert!(srt.contains("4\n"));
        assert!(srt.contains("0.4s RUST BOOT!"));
        assert!(srt.contains("SHIP FREEMODOS"));

        // 4. FFmpeg 1080x1920 Render Pipeline Script (/home/reel_render.sh)
        doc.export_ffmpeg_to_fs(&mut fs).expect("FFmpeg export");
        let sh_bytes = fs.read_file(EXPORT_FFMPEG_PATH, 64 * 1024).unwrap();
        let sh = core::str::from_utf8(&sh_bytes).unwrap();
        assert!(sh.starts_with("#!/usr/bin/env sh\n"));
        assert!(sh.contains("crop="));
        assert!(sh.contains("scale=1080:1920"));
        assert!(sh.contains("eq="));
        assert!(sh.contains("drawtext="));
        assert!(sh.contains("concat=n=4:v=1:a=0"));

        // 5. Lossless .reel.json Save & Load Round-Trip (with UTF-8 + escaped quotes)
        doc.set_hook_text("FreeModOS \"Launch\" 릴스!");
        doc.set_caption_text("Pure Rust 9:16 creator");
        doc.set_pan_x(25);
        doc.set_pan_y(-15);
        doc.set_zoom_pct(150);
        doc.set_safe_zone(SafeZone::TikTok);
        doc.set_bpm(140);
        let expected_project = doc.project.clone();

        doc.save_project_to_fs(&mut fs).expect("save .reel.json");
        doc.new_blank_project();
        assert_ne!(doc.project, expected_project);

        doc.load_project_from_fs(&fs).expect("load .reel.json");
        assert_eq!(doc.project, expected_project);
    }

    #[test]
    fn semantic_tree_invariants_and_full_action_routing() {
        let mut doc = ReelDocument::new();
        let mut fs = MemoryFs::new();

        let tree = build_semantic_tree(&doc);
        tree.assert_valid_v3(WIN_W, WIN_H);
        assert_eq!(tree.len(), 66, "showcase semantic v3 tree must expose 66 nodes");
        assert!(tree.len() <= 96, "semantic tree must stay <= 96 nodes (got {})", tree.len());

        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        assert_eq!(tree.find(NID_STAGE).unwrap().role, Role::Canvas);
        assert_eq!(tree.find(NID_PAN_X_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_PAN_Y_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_ZOOM_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_TIMELINE_RULER).unwrap().role, Role::Slider);
        assert_eq!(tree.find(NID_CLIPS_TRACK).unwrap().role, Role::ScrollArea);
        assert_eq!(tree.find(NID_CLIP_BASE).unwrap().parent_id, NID_CLIPS_TRACK);

        let interactive = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .count();
        assert_eq!(interactive, 65, "showcase semantic v3 tree must expose 65 interactive controls");
        assert!(
            (35..=80).contains(&interactive),
            "interactive control count must be in 35..=80 (got {interactive})"
        );

        let ids: BTreeSet<u32> = tree.nodes().iter().map(|n| n.id).collect();
        assert_eq!(ids.len(), tree.len(), "all semantic node IDs must be unique");

        let fp0 = tree.fingerprint();

        // Exercise zero-coord semantic actions across every studio subsystem
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SAFE_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.safe_zone, SafeZone::TikTok);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_REFRAME_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().reframe, ReframePreset::RightFocus);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAN_X_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAN_X_DEC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAN_Y_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAN_Y_DEC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_DEC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_LOOK_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().look, ColorLook::HighContrastBw);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_HOOK_INPUT,
                SemanticAction::SetValue("SEMANTIC HOOK")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().hook_text, "SEMANTIC HOOK");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_CAPTION_INPUT,
                SemanticAction::SetValue("Automated caption test")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().caption_text, "Automated caption test");

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TEMPLATE_BASE + 1, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().template, TitleTemplate::NeonPill);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_POSITION_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().position, TitlePosition::LowerThird);

        // Timeline & BPM actions
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BPM_BASE + 2, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.bpm, 140);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_BEAT_SNAP, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SNAP_CUT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_TRIM_LONGER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_TRIM_SHORTER, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_ADD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.clips.len(), 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_DUP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.clips.len(), 6);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_DEL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.clips.len(), 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_PREV, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TL_NEXT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLIP_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_clip, 2);

        // Stage direct commands
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("pan:30,-10")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.active().pan_x, doc.active().pan_y), (30, -10));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("zoom:160")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().zoom_pct, 160);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::SetValue("beat:3")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.playhead_ms, beat_ms(140) * 2);

        // Save, Export GIF/PNG/SRT/FFmpeg, Undo/Redo, Play, New, Reload
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_PATH_INPUT,
                SemanticAction::SetValue("/home/sem_test.reel.json")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_SAVE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_GIF, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_PNG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_SRT, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_EXPORT_FFMPEG, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_UNDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_REDO, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert!(doc.playing);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_NEW, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_LOAD, SemanticAction::Invoke), SemanticOutcome::Ok);
        assert_eq!(handle_semantic_act(&mut doc, &mut fs, NID_RELOAD_DEMO, SemanticAction::Invoke), SemanticOutcome::Ok);

        let tree_after = build_semantic_tree(&doc);
        tree_after.assert_valid_v3(WIN_W, WIN_H);
        assert_ne!(fp0, tree_after.fingerprint());
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, 9999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
    }

    #[test]
    fn layout_hit_testing_maps_controls_accurately() {
        let doc = ReelDocument::new();
        let center = |r: gui_core::Rect| ((r.left + r.right) / 2, (r.top + r.bottom) / 2);

        let (x, y) = center(layout::export_gif_rect());
        assert_eq!(layout::hit_ui(x, y, &doc.project), Some(UiTarget::ExportGif));

        let (x, y) = center(layout::safe_zone_rect(0));
        assert_eq!(layout::hit_ui(x, y, &doc.project), Some(UiTarget::SafeZoneBtn(0)));

        let (x, y) = center(layout::PHONE_SCREEN_RECT);
        assert_eq!(layout::hit_ui(x, y, &doc.project), Some(UiTarget::PhoneStage));

        let (x, y) = center(layout::hook_input_rect());
        assert_eq!(layout::hit_ui(x, y, &doc.project), Some(UiTarget::HookInput));

        let (x, y) = center(layout::bpm_rect(1));
        assert_eq!(layout::hit_ui(x, y, &doc.project), Some(UiTarget::BpmBtn(1)));

        let (x, y) = center(layout::clip_bar_rect(&doc.project, 2));
        assert_eq!(layout::hit_ui(x, y, &doc.project), Some(UiTarget::ClipBar(2)));

        // Slider mapping boundaries
        let px_tr = layout::pan_x_track_rect();
        assert_eq!(layout::pan_x_from_track(px_tr.left + 4), -100);
        assert_eq!(layout::pan_x_from_track(px_tr.right - 4), 100);
        let z_tr = layout::zoom_track_rect();
        assert_eq!(layout::zoom_from_track(z_tr.left + 4), 100);
        assert_eq!(layout::zoom_from_track(z_tr.right - 4), 200);

        // Verify exact 9:16 phone stage aspect ratio
        assert_eq!(layout::PHONE_SCREEN_RECT.width() * 16, layout::PHONE_SCREEN_RECT.height() * 9);
        assert_eq!(String::from("ok"), "ok");
    }

    #[test]
    fn edge_cases_json_error_handling_last_clip_guard_and_max_clips() {
        let mut doc = ReelDocument::new();
        doc.new_blank_project();
        assert_eq!(doc.project.clips.len(), 1);
        // Deleting the last clip must be rejected gracefully
        doc.delete_active_clip();
        assert_eq!(doc.project.clips.len(), 1);

        // Adding clips caps cleanly at MAX_CLIPS (12) and semantic tree stays <= 96
        for _ in 0..20 {
            doc.add_clip();
        }
        assert_eq!(doc.project.clips.len(), crate::model::MAX_CLIPS);
        let max_tree = build_semantic_tree(&doc);
        max_tree.assert_valid_v3(WIN_W, WIN_H);
        assert!(max_tree.len() <= 96);

        // Malformed JSON and empty-clips JSON return clean errors without panicking
        assert!(crate::export::parse_project_json("not json").is_err());
        assert!(crate::export::parse_project_json("{\"title\":\"x\",\"clips\":[]}").is_err());
    }

    #[test]
    fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
        let mut doc = ReelDocument::new();
        let mut fs = MemoryFs::new();

        // 1. Sliders: Adjust & SetValue on Pan X, Pan Y, Zoom, Timeline Ruler
        let t = build_semantic_tree(&doc);
        assert_ne!(t.find(NID_PAN_X_SLIDER).unwrap().states & CAP_ADJUST, 0);
        assert_ne!(t.find(NID_CLIPS_TRACK).unwrap().states & CAP_SCROLL, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAN_X_SLIDER, SemanticAction::Adjust("+25")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().pan_x, 25);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_PAN_Y_SLIDER, SemanticAction::Adjust("=-20")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().pan_y, -20);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_SLIDER, SemanticAction::Adjust("max")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().zoom_pct, 200);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ZOOM_SLIDER, SemanticAction::Adjust("dec")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().zoom_pct, 190);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_RULER, SemanticAction::Adjust("+500")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.playhead_ms, 1100);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_TIMELINE_RULER, SemanticAction::Scroll("start")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.playhead_ms, 0);

        // 2. Scroll on Clips Track & 9:16 Stage Canvas
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLIPS_TRACK, SemanticAction::Scroll("next")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_clip, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLIPS_TRACK, SemanticAction::Scroll("bottom")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_clip, 3);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_CLIPS_TRACK, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active_clip, 0);

        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Scroll("dx=-15 dy=10")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.active().pan_x, doc.active().pan_y), (10, -10));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STAGE, SemanticAction::Adjust("=145")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().zoom_pct, 145);

        // 3. Complete NID_APP_CTL Command + SetValue fallback coverage
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("bpm 140")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.bpm, 140);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("beat_snap off")),
            SemanticOutcome::Ok
        );
        assert!(!doc.project.beat_snap);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("beat_snap on")),
            SemanticOutcome::Ok
        );
        assert!(doc.project.beat_snap);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("safe_zone tiktok")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.project.safe_zone, SafeZone::TikTok);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("reframe left")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().reframe, ReframePreset::LeftFocus);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("pan x=15 y=-5")),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.active().pan_x, doc.active().pan_y), (15, -5));
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("zoom =175")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().zoom_pct, 175);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("look bw")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().look, ColorLook::HighContrastBw);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("hook \"V3 LAUNCH\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().hook_text, "V3 LAUNCH");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("caption \"Zero-coord control\"")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().caption_text, "Zero-coord control");
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("template neon")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().template, TitleTemplate::NeonPill);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command("position lower")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.active().position, TitlePosition::LowerThird);

        for cmd in [
            "play on",
            "pause",
            "loop off",
            "loop on",
            "seek beat=3",
            "clip.select 2",
            "clip.add",
            "clip.dup",
            "clip.trim +1",
            "clip.snap",
            "clip.delete",
            "path /home/v3_test.reel.json",
            "save",
            "export.gif",
            "export.png",
            "export.srt",
            "export.ffmpeg",
            "undo",
            "redo",
            "new",
            "load /home/v3_test.reel.json",
            "demo",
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

        // Malformed commands cleanly return Unsupported
        for bad in ["", "unknown_cmd", "bpm 999", "safe_zone bogus", "reframe mars", "look neon", "clip.select 99", "zoom bogus"] {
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
        let mut doc = ReelDocument::new();
        let mut fs = MemoryFs::new();
        assert!(!doc.sem_log.is_empty(), "startup must emit app.start log");
        assert_eq!(doc.sem_log.entries()[0].verb, "app.start");

        let tree = build_semantic_tree(&doc);
        let mut logger = SemanticLogger::new("reelstudio");
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("safe_zone reels")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.project.safe_zone, SafeZone::InstagramReels);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "ReelStudio Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = ReelDocument::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"reelstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "schema missing verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&ReelDocument::new())"
        );
    }
}
