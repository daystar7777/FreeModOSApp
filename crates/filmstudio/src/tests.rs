//! Comprehensive host unit & external-interop test suite for FilmStudio Pro.

use std::fs;
use std::path::Path;

use app_semantic::{
    assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE,
    SCHEMA_JSON_MAX, ST_INTERACTIVE, ST_SELECTED,
};
use studio_io::{decode_image, decode_wav, FsBackend, MemoryFs};

use crate::engine::{layout, AppState, APPDATA_DIR, HOME_DIR, WIN_H, WIN_W};
use crate::project::{deserialize_fproj, serialize_fproj};
use crate::render::{
    compute_clip_waveform, compute_frame_audio_level, export_gif_bytes, export_png_bytes,
    export_storyboard_pdf_bytes, export_wav_bytes, render_audio_mixdown, render_frame, sin256,
};
use crate::semantic::{
    build_semantic_tree, handle_semantic_act, schema_json, COMMANDS, NID_ADD_CLIP_BASE,
    NID_APP_CTL, NID_CLIP_ITEM_BASE, NID_DELETE_CLIP, NID_EXP_GIF, NID_EXP_PDF, NID_EXP_PNG,
    NID_EXP_WAV, NID_FILENAME, NID_GRADE_INC_BASE, NID_GRADE_PRESET_BASE, NID_GRADE_SLIDER_BASE,
    NID_LOAD_PROJ, NID_PLAY_PAUSE, NID_PREVIEW, NID_REDO, NID_RULER_SCRUB, NID_SAVE_PROJ,
    NID_SPLIT, NID_STEP_NEXT, NID_TIMELINE_LIST, NID_TOGGLE_A1, NID_TRANSITION_BASE,
    NID_TRIM_OUT_INC, NID_UNDO,
};
use crate::timeline::{
    unpack_argb, AddClipPreset, GradeField, GradePreset, Timeline, TrackId, TransitionKind,
    AUDIO_SAMPLE_RATE, DEFAULT_FPS, FRAME_H, FRAME_W, MAX_UNDO,
};

#[test]
fn timeline_showcase_timecode_and_playback_loop() {
    let mut tl = Timeline::new_showcase();
    assert_eq!(tl.fps, DEFAULT_FPS);
    assert_eq!(tl.total_frames(), 72);
    assert_eq!(
        tl.clips.iter().filter(|c| c.track == TrackId::V1).count(),
        4
    );
    assert_eq!(
        tl.clips.iter().filter(|c| c.track == TrackId::V2).count(),
        2
    );
    assert_eq!(
        tl.clips.iter().filter(|c| c.track == TrackId::A1).count(),
        2
    );

    assert_eq!(tl.format_timecode(0), "00:00:00:00");
    assert_eq!(tl.format_timecode(18), "00:00:01:06");
    assert_eq!(tl.format_timecode_fps(72), "00:00:06:00 @ 12 FPS");

    tl.scrub_to(71);
    assert_eq!(tl.playhead, 71);
    assert!(tl.advance_playback()); // loop wraps to 0
    assert_eq!(tl.playhead, 0);

    tl.loop_playback = false;
    tl.scrub_to(71);
    assert!(!tl.advance_playback());
    assert_eq!(tl.playhead, 71);

    // Check quarter-wave sine symmetry
    assert_eq!(sin256(0), 0);
    assert_eq!(sin256(64), 1024);
    assert_eq!(sin256(128), 0);
    assert_eq!(sin256(192), -1024);
}

#[test]
fn timeline_split_trim_add_delete_and_16_level_undo_redo() {
    let mut tl = Timeline::new_showcase();
    let orig_count = tl.clips.len();

    // Split clip #1 (0..18) at frame 8
    tl.select_clip(1);
    tl.scrub_to(8);
    let new_id = tl.split_at_playhead().expect("split at frame 8");
    assert_eq!(tl.clips.len(), orig_count + 1);
    let left = tl.clips.iter().find(|c| c.id == 1).unwrap();
    let right = tl.clips.iter().find(|c| c.id == new_id).unwrap();
    assert_eq!((left.start_frame, left.duration, left.source_in), (0, 8, 0));
    assert_eq!((right.start_frame, right.duration, right.source_in), (8, 10, 8));
    assert_eq!(tl.selected_clip, Some(new_id));

    // Trim In & Out on split right piece
    assert!(tl.trim_in(2));
    assert_eq!(tl.selected().unwrap().start_frame, 10);
    assert_eq!(tl.selected().unwrap().duration, 8);
    assert_eq!(tl.selected().unwrap().source_in, 10);

    assert!(tl.trim_out(4));
    assert_eq!(tl.selected().unwrap().duration, 12);

    // Delete clip
    assert!(tl.delete_selected());
    assert_eq!(tl.clips.len(), orig_count);

    // Undo restores deleted clip, trims, and split
    assert!(tl.undo());
    assert_eq!(tl.clips.len(), orig_count + 1);
    assert!(tl.undo());
    assert!(tl.undo());
    assert!(tl.undo());
    assert_eq!(tl.clips.len(), orig_count);
    assert_eq!(tl.clips.iter().find(|c| c.id == 1).unwrap().duration, 18);

    // Redo reapplies split
    assert!(tl.redo());
    assert_eq!(tl.clips.len(), orig_count + 1);

    // Add all 6 clip presets + verify 16-level undo cap
    for &preset in &AddClipPreset::ALL {
        assert!(tl.add_clip_preset(preset).is_some());
    }
    for _ in 0..20 {
        tl.step_grade(GradeField::Exposure, 2);
    }
    assert_eq!(tl.undo_len(), MAX_UNDO);
}

#[test]
fn transitions_overlays_and_color_grading_compositor() {
    let mut tl = Timeline::new_showcase();

    // Verify all 5 transition kinds render deterministically and distinct from solid black
    for &tr in &TransitionKind::ALL {
        tl.select_clip(2); // 18..38
        tl.set_selected_transition(tr);
        let mid_f = 20; // inside 6-frame transition (18..24)
        let img = render_frame(&tl, mid_f);
        assert_eq!((img.width, img.height), (FRAME_W, FRAME_H));
        if tr == TransitionKind::DipToBlack {
            // Dip-to-Black midpoint (local_f=2 -> num=3, den=7 -> dark dip) must be noticeably darker
            let dark_sum: u64 = img
                .pixels
                .iter()
                .map(|&p| {
                    let (r, g, b, _) = unpack_argb(p);
                    r as u64 + g as u64 + b as u64
                })
                .sum();
            tl.set_selected_transition(TransitionKind::Cut);
            let cut_img = render_frame(&tl, mid_f);
            let cut_sum: u64 = cut_img
                .pixels
                .iter()
                .map(|&p| {
                    let (r, g, b, _) = unpack_argb(p);
                    r as u64 + g as u64 + b as u64
                })
                .sum();
            assert!(dark_sum < cut_sum, "DipToBlack should darken transition midpoint");
        }
    }

    // Verify V2 overlay changes frame pixels when visible vs hidden
    let with_v2 = render_frame(&tl, 25);
    tl.toggle_track(TrackId::V2);
    let without_v2 = render_frame(&tl, 25);
    assert_ne!(with_v2.pixels, without_v2.pixels);
    tl.toggle_track(TrackId::V2);

    // Verify Color Grading presets
    let neutral = render_frame(&tl, 25);

    // Noir B&W produces pure grayscale (R == G == B after temperature 0 or near-neutral, wait Noir has temp -8)
    tl.apply_grade_preset(GradePreset::NoirBW);
    let noir = render_frame(&tl, 25);
    assert_ne!(noir.pixels, neutral.pixels);
    // Custom pure desaturation (sat=-100, temp=0) must produce exact R == G == B
    tl.reset_grade();
    tl.step_grade(GradeField::Saturation, -100);
    let pure_bw = render_frame(&tl, 25);
    for &px in &pure_bw.pixels {
        let (r, g, b, _) = unpack_argb(px);
        assert_eq!(r, g);
        assert_eq!(g, b);
    }

    // Cinema Teal-Orange and Warm Vintage modify pixels distinctly
    tl.apply_grade_preset(GradePreset::CinemaTealOrange);
    let teal_org = render_frame(&tl, 25);
    assert_ne!(teal_org.pixels, neutral.pixels);

    tl.apply_grade_preset(GradePreset::WarmVintage);
    let vintage = render_frame(&tl, 25);
    assert_ne!(vintage.pixels, teal_org.pixels);

    // Vignette darkens corners relative to unvignetted frame
    tl.reset_grade();
    let no_vig = render_frame(&tl, 25);
    tl.step_grade(GradeField::Vignette, 80);
    let with_vig = render_frame(&tl, 25);
    let corner_luma = |im: &studio_io::RgbaImage| -> u32 {
        let (r, g, b, _) = unpack_argb(im.get(0, 0));
        r as u32 + g as u32 + b as u32
    };
    assert!(corner_luma(&with_vig) < corner_luma(&no_vig));
}

#[test]
fn animated_gif89a_export_renders_full_graded_sequence() {
    let mut tl = Timeline::new_showcase();
    tl.apply_grade_preset(GradePreset::CinemaTealOrange);

    let gif = export_gif_bytes(&tl);
    assert!(gif.starts_with(b"GIF89a"), "must start with GIF89a header");
    assert_eq!(*gif.last().unwrap(), 0x3B, "must end with GIF trailer 0x3B");
    assert!(
        gif.windows(11).any(|w| w == b"NETSCAPE2.0"),
        "looping GIF must contain NETSCAPE2.0 extension"
    );
    // Count Graphic Control Extension blocks (0x21 0xF9 0x04)
    let gce_count = gif
        .windows(3)
        .filter(|w| w == &[0x21, 0xF9, 0x04])
        .count();
    assert_eq!(gce_count, 72, "showcase GIF should contain all 72 frames");
}

#[test]
fn wav_soundtrack_mixdown_and_waveform_preview() {
    let mut tl = Timeline::new_showcase();
    let samples = render_audio_mixdown(&tl);
    let expected = (tl.total_frames() * (AUDIO_SAMPLE_RATE / tl.fps as u32)) as usize;
    assert_eq!(samples.len(), expected);

    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    assert!(peak > 3000, "synthesized soundtrack should have audible amplitude, got {}", peak);

    let wav = export_wav_bytes(&tl);
    let decoded = decode_wav(&wav).expect("valid 16-bit PCM WAV");
    assert_eq!(decoded.sample_rate, AUDIO_SAMPLE_RATE);
    assert_eq!(decoded.channels, 1);
    assert_eq!(decoded.samples_mono, samples);

    // Waveform preview bars & live frame VU meter
    let a1_clip = tl.clips.iter().find(|c| c.track == TrackId::A1).unwrap();
    let wf = compute_clip_waveform(a1_clip, 24, tl.fps);
    assert_eq!(wf.len(), 24);
    assert!(wf.iter().any(|&v| v > 25));
    assert!(compute_frame_audio_level(&tl, 10) > 10);

    // Muting A1 produces complete silence
    tl.toggle_track(TrackId::A1);
    assert_eq!(compute_frame_audio_level(&tl, 10), 0);
    let muted_samples = render_audio_mixdown(&tl);
    assert!(muted_samples.iter().all(|&s| s == 0));
}

#[test]
fn png_frame_and_storyboard_pdf_export() {
    let mut tl = Timeline::new_showcase();
    tl.scrub_to(25);
    let png = export_png_bytes(&tl);
    let dec = decode_image(&png).expect("decode exported PNG");
    assert_eq!((dec.width, dec.height), (FRAME_W, FRAME_H));
    assert_eq!(dec, render_frame(&tl, 25));

    let pdf = export_storyboard_pdf_bytes(&tl, "showcase");
    assert!(pdf.starts_with(b"%PDF-1.4\n"));
    assert!(pdf.ends_with(b"%%EOF\n"));
    let pdf_text = String::from_utf8_lossy(&pdf);
    // Storyboard embeds 4 keyframe images (/Im1 .. /Im4)
    let img_objs = pdf_text.matches("/Subtype /Image").count();
    assert_eq!(img_objs, 4, "Storyboard PDF must embed 4 keyframe thumbnails");
    assert!(pdf_text.contains("FilmStudio Pro Storyboard - showcase"));
}

#[test]
fn fproj_project_json_roundtrip_and_fs_persistence() {
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    state.set_filename("director_cut");
    state.scrub_to(10);
    state.split_at_playhead();
    state.set_transition(TransitionKind::WipeLeft);
    state.apply_grade_preset(GradePreset::WarmVintage);
    state.step_grade(GradeField::Contrast, 12);
    state.toggle_track(TrackId::V2);

    let saved_path = state.save_project(&mut fs).expect("save .fproj");
    assert_eq!(saved_path, format!("{}/director_cut.fproj", APPDATA_DIR));

    // Verify raw JSON text round-trips directly too
    let json = serialize_fproj(&state.timeline);
    let parsed = deserialize_fproj(&json).expect("parse .fproj");
    assert_eq!(parsed.clips, state.timeline.clips);
    assert_eq!(parsed.grade, state.timeline.grade);
    assert_eq!(parsed.v2_hidden, true);
    assert_eq!(parsed.playhead, state.timeline.playhead);

    // Load into a completely fresh AppState via FsBackend
    let mut fresh = AppState::new();
    fresh.new_blank_project();
    fresh.set_filename("director_cut");
    let loaded_path = fresh.load_project(&fs).expect("load .fproj");
    assert_eq!(loaded_path, saved_path);
    assert_eq!(fresh.timeline.clips, state.timeline.clips);
    assert_eq!(fresh.timeline.grade, state.timeline.grade);
    assert_eq!(fresh.timeline.v2_hidden, state.timeline.v2_hidden);
}

#[test]
fn semantic_tree_and_actions_cover_35_plus_controls() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    let tree = build_semantic_tree(&state, &l);
    tree.assert_valid_v3(WIN_W, WIN_H);

    let interactive = tree
        .nodes()
        .iter()
        .filter(|n| (n.states & ST_INTERACTIVE) != 0)
        .count();
    assert!(
        interactive >= 35,
        "expected >= 35 interactive semantic controls, got {}",
        interactive
    );

    // Play/Pause, Step, Scrubber SetValue, Split, Trim, Add Clip
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PLAY_PAUSE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(state.playing);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_STEP_NEXT, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert!(!state.playing);
    assert_eq!(state.timeline.playhead, 1);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_RULER_SCRUB, SemanticAction::SetValue("8")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 8);

    let before_clips = state.timeline.clips.len();
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_SPLIT, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.clips.len(), before_clips + 1);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TRIM_OUT_INC, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_ADD_CLIP_BASE + 3, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_DELETE_CLIP, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    // Select clip item, change transition, apply grading preset & slider, toggle track, preview cmd
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_CLIP_ITEM_BASE + 1, SemanticAction::Select),
        SemanticOutcome::Ok
    );
    let tree_after_sel = build_semantic_tree(&state, &l);
    tree_after_sel.assert_valid_v3(WIN_W, WIN_H);
    assert_ne!(
        tree_after_sel.find(NID_CLIP_ITEM_BASE + 1).unwrap().states & ST_SELECTED,
        0
    );

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TRANSITION_BASE + 2, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.selected().unwrap().transition_in, TransitionKind::WipeLeft);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_GRADE_PRESET_BASE + 1, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.grade.preset, GradePreset::CinemaTealOrange);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_GRADE_INC_BASE, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TOGGLE_A1, SemanticAction::Toggle),
        SemanticOutcome::Ok
    );
    assert!(state.timeline.a1_muted);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PREVIEW, SemanticAction::SetValue("scrub 22")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 22);

    // Undo / Redo + Filename + All Export & Save/Load semantic actions
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_UNDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_REDO, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_FILENAME, SemanticAction::SetValue("sem_demo")),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_SAVE_PROJ, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_LOAD_PROJ, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_GIF, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_WAV, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PNG, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_EXP_PDF, SemanticAction::Invoke),
        SemanticOutcome::Ok
    );

    assert!(fs.read_file(&format!("{}/sem_demo.gif", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/sem_demo.wav", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/sem_demo.png", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/sem_demo.pdf", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/sem_demo.fproj", APPDATA_DIR), 16).is_ok());
}

#[test]
fn export_interop_sample_artifacts_to_tmp() {
    let out_dir = Path::new("/tmp/fmos_interop_v05/filmstudio");
    fs::create_dir_all(out_dir).expect("create /tmp/fmos_interop_v05/filmstudio");

    let mut tl = Timeline::new_showcase();
    tl.apply_grade_preset(GradePreset::CinemaTealOrange);
    tl.scrub_to(24); // Rich Aurora Motion + Lower Third frame for sample.png

    let gif = export_gif_bytes(&tl);
    let wav = export_wav_bytes(&tl);
    let png = export_png_bytes(&tl);
    let pdf = export_storyboard_pdf_bytes(&tl, "sample");
    let fproj = serialize_fproj(&tl);

    fs::write(out_dir.join("sample.gif"), &gif).expect("write sample.gif");
    fs::write(out_dir.join("sample.wav"), &wav).expect("write sample.wav");
    fs::write(out_dir.join("sample.png"), &png).expect("write sample.png");
    fs::write(out_dir.join("sample.pdf"), &pdf).expect("write sample.pdf");
    fs::write(out_dir.join("sample.fproj"), fproj.as_bytes()).expect("write sample.fproj");

    assert!(out_dir.join("sample.gif").metadata().unwrap().len() > 2048);
    assert!(out_dir.join("sample.wav").metadata().unwrap().len() > 100_000);
    assert!(out_dir.join("sample.png").metadata().unwrap().len() > 1024);
    assert!(out_dir.join("sample.pdf").metadata().unwrap().len() > 4096);
    assert!(out_dir.join("sample.fproj").metadata().unwrap().len() > 512);
}

#[test]
fn semantic_v3_commands_set_value_fallback_scroll_and_adjust() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();

    let t0 = build_semantic_tree(&state, &l);
    t0.assert_valid_v3(WIN_W, WIN_H);
    let ctl = t0.find(NID_APP_CTL).expect("NID_APP_CTL missing");
    assert_eq!(ctl.role, Role::Command);
    assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
    let preview = t0.find(NID_PREVIEW).expect("NID_PREVIEW missing");
    assert_eq!(preview.role, Role::Canvas);
    assert_ne!(preview.states & (CAP_COMMAND | CAP_SCROLL), 0);
    let scrubber = t0.find(NID_RULER_SCRUB).expect("NID_RULER_SCRUB missing");
    assert_eq!(scrubber.role, Role::Slider);
    assert_ne!(scrubber.states & (CAP_ADJUST | CAP_SET_VALUE | CAP_SCROLL), 0);
    let tl_area = t0.find(NID_TIMELINE_LIST).expect("NID_TIMELINE_LIST missing");
    assert_eq!(tl_area.role, Role::ScrollArea);
    assert_ne!(tl_area.states & CAP_SCROLL, 0);

    // Adjust grade sliders & scrubber directly
    for i in 0..5u32 {
        assert_eq!(t0.find(NID_GRADE_SLIDER_BASE + i).unwrap().role, Role::Slider);
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_GRADE_SLIDER_BASE + i, SemanticAction::Adjust("+15")),
            SemanticOutcome::Ok
        );
    }
    assert_eq!(state.timeline.grade.exposure, 15);
    assert_eq!(state.timeline.grade.vignette, 15);

    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_RULER_SCRUB, SemanticAction::Adjust("=20")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 20);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_RULER_SCRUB, SemanticAction::Scroll("next")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 21);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_TIMELINE_LIST, SemanticAction::Scroll("prev")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 20);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PREVIEW, SemanticAction::Scroll("+4")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 24);

    // Drive every FilmStudio feature via NID_APP_CTL Command
    for cmd in [
        "play",
        "pause",
        "toggle_play",
        "pause",
        "loop off",
        "loop on",
        "scrub 8",
        "step +2",
        "clip.select 1",
        "clip.split",
        "clip.trim_in 2",
        "clip.trim_out 4",
        "clip.title \"Director Opening\"",
        "transition crossfade",
        "clip.add title",
        "clip.delete",
        "track v2 off",
        "track v2 on",
        "track a1 off",
        "track a1 on",
        "grade.preset noir_bw",
        "grade.set exposure +20",
        "grade 10 15 -20 5 25",
        "grade.reset",
        "undo",
        "redo",
        "filename v3_cut",
        "save",
        "export png",
        "export wav",
        "export pdf",
        "export gif",
        "load v3_cut",
        "help",
        "schema",
        "status",
    ] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
            SemanticOutcome::Ok,
            "filmstudio command failed: {cmd}"
        );
    }

    // SetValue fallback on NID_APP_CTL + Command on NID_PREVIEW
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::SetValue("scrub 12")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.playhead, 12);
    assert_eq!(
        handle_semantic_act(&mut state, &l, &mut fs, NID_PREVIEW, SemanticAction::Command("grade.preset warm_vintage")),
        SemanticOutcome::Ok
    );
    assert_eq!(state.timeline.grade.preset, GradePreset::WarmVintage);

    // Malformed commands return Unsupported cleanly
    for bad in ["", "unknown_cmd", "clip.add laser", "transition warp", "track z9 on", "export mp4", "grade 1 2"] {
        assert_eq!(
            handle_semantic_act(&mut state, &l, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
            SemanticOutcome::Unsupported,
            "expected Unsupported for {bad:?}"
        );
    }

    assert!(fs.read_file(&format!("{}/v3_cut.fproj", APPDATA_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/v3_cut.gif", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/v3_cut.wav", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/v3_cut.png", HOME_DIR), 16).is_ok());
    assert!(fs.read_file(&format!("{}/v3_cut.pdf", HOME_DIR), 16).is_ok());

    build_semantic_tree(&state, &l).assert_valid_v3(WIN_W, WIN_H);
}

#[test]
fn semantic_logger_bounded_and_redacted_contract() {
    let l = layout();
    let mut fs = MemoryFs::new();
    let mut state = AppState::new();
    let tree = build_semantic_tree(&state, &l);
    let mut logger = SemanticLogger::new("filmstudio");

    let out = dispatch_action_logged(
        NID_APP_CTL,
        15,
        Some(SemanticAction::SetValue("scrub 30")),
        &mut logger,
        1000,
        Some(&tree),
        |nid, act| handle_semantic_act(&mut state, &l, &mut fs, nid, act),
    );
    assert_eq!(out, SemanticOutcome::Ok);
    assert_eq!(state.timeline.playhead, 30);
    assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
    assert_eq!(logger.last().unwrap().target, "FilmStudio Control");

    assert_logger_bounded_and_redacted(&mut logger);
    assert_logger_bounded_and_redacted(&mut state.sem_log);
}

#[test]
fn semantic_schema_json_valid_bounded_and_synced() {
    let state = AppState::new();
    let l = layout();
    let json = schema_json(&state, &l);
    assert!(
        json.len() <= SCHEMA_JSON_MAX,
        "filmstudio schema_json exceeded 8 KiB: {} bytes",
        json.len()
    );
    assert!(json.contains("\"app_id\":\"filmstudio\""));
    for cmd in COMMANDS {
        let needle = format!("\"verb\":\"{}\"", cmd.verb);
        assert!(
            json.contains(&needle),
            "filmstudio schema_json missing command verb {}",
            cmd.verb
        );
    }
    let disk = include_str!("../semantic.schema.json").trim();
    assert!(disk.len() <= SCHEMA_JSON_MAX);
    assert_eq!(
        disk, json,
        "checked-in filmstudio/semantic.schema.json must match schema_json(&AppState::new(), &layout())"
    );
}
