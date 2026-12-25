//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for FilmStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).
//! Exposes 50+ labeled interactive controls within `MAX_NODES = 96` (transport, razor split,
//! trim in/out, delete, color grading sliders & presets, transitions, add clips, track toggles,
//! timeline scrubber, clip selector items, filename box, and GIF/WAV/PNG/PDF/.fproj I/O).

use alloc::format;
use alloc::string::String;

use app_semantic::{
    Role, SemanticAction, SemanticOutcome, SemanticTree, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

use crate::engine::{AppState, FocusArea, Layout};
use crate::timeline::{AddClipPreset, GradeField, GradePreset, TrackId, TransitionKind, MAX_CLIPS};

// ============================================================================
// Stable Semantic Node IDs
// ============================================================================

// Toolbar (10..=20)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE_PROJ: u32 = 11;
pub const NID_LOAD_PROJ: u32 = 12;
pub const NID_EXP_GIF: u32 = 13;
pub const NID_EXP_WAV: u32 = 14;
pub const NID_EXP_PNG: u32 = 15;
pub const NID_EXP_PDF: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_DEMO: u32 = 19;
pub const NID_FILENAME: u32 = 20;

// Preview & Transport (30..=43)
pub const NID_PREVIEW: u32 = 30;
pub const NID_TIMECODE: u32 = 31;
pub const NID_JUMP_START: u32 = 32;
pub const NID_STEP_PREV: u32 = 33;
pub const NID_PLAY_PAUSE: u32 = 34;
pub const NID_STEP_NEXT: u32 = 35;
pub const NID_JUMP_END: u32 = 36;
pub const NID_SPLIT: u32 = 37;
pub const NID_TRIM_IN_DEC: u32 = 38;
pub const NID_TRIM_IN_INC: u32 = 39;
pub const NID_TRIM_OUT_DEC: u32 = 40;
pub const NID_TRIM_OUT_INC: u32 = 41;
pub const NID_DELETE_CLIP: u32 = 42;
pub const NID_LOOP_TOGGLE: u32 = 43;

// Color Grading Inspector (50..=69)
pub const NID_GRADE_RESET: u32 = 50;
pub const NID_GRADE_PRESET_BASE: u32 = 51; // 51..=54 (4 presets)
pub const NID_GRADE_DEC_BASE: u32 = 56;    // 56..=60 (5 fields -)
pub const NID_GRADE_INC_BASE: u32 = 61;    // 61..=65 (5 fields +)

// Transitions & Add Clips (70..=85)
pub const NID_TRANSITION_BASE: u32 = 70; // 70..=74 (5 transitions)
pub const NID_ADD_CLIP_BASE: u32 = 76;   // 76..=81 (6 clip types)

// Timeline Controls (90..=119)
pub const NID_RULER_SCRUB: u32 = 90;
pub const NID_TOGGLE_V2: u32 = 91;
pub const NID_TOGGLE_V1: u32 = 92;
pub const NID_TOGGLE_A1: u32 = 93;
pub const NID_CLIP_ITEM_BASE: u32 = 100; // 100..=115 (up to 16 clip items)
pub const SEMANTIC_CLIPS_MAX: usize = 16;

// Status Bar (130)
pub const NID_STATUS: u32 = 130;

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let tl = &state.timeline;
    let total = tl.total_frames();
    let sel_clip = tl.selected();

    // 1. Toolbar (11 nodes)
    tree.button(NID_NEW, l.btn_new, "New Project", true, false);
    tree.button(NID_SAVE_PROJ, l.btn_save, "Save Project (.fproj)", true, false);
    tree.button(NID_LOAD_PROJ, l.btn_load, "Load Project (.fproj)", true, false);
    tree.button(NID_EXP_GIF, l.btn_exp_gif, "Export Animated GIF", true, false);
    tree.button(NID_EXP_WAV, l.btn_exp_wav, "Export WAV Audio", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export Frame PNG", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export Storyboard PDF", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", tl.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", tl.redo_len() > 0, false);
    tree.button(NID_DEMO, l.btn_demo, "Load Cinematic Showcase", true, false);
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Project Filename",
        &state.filename,
        state.focus == FocusArea::Filename,
    );

    // 2. Preview Viewport & Timecode (2 nodes)
    {
        let clip_desc = sel_clip
            .map(|c| format!("{} [{}]", c.name, c.track.code()))
            .unwrap_or_else(|| String::from("None"));
        let val = format!(
            "{} | {} | Clips:{} | Grade:{} | {}",
            tl.format_timecode_fps(tl.playhead),
            if state.playing { "Playing" } else { "Paused" },
            tl.clips.len(),
            tl.grade.preset.short_label(),
            clip_desc
        );
        tree.document(
            NID_PREVIEW,
            l.preview_viewport,
            "Video Composite Preview",
            &val,
            state.focus == FocusArea::Timeline,
        );
    }
    tree.label_val(
        NID_TIMECODE,
        l.timecode_pill,
        "Timecode",
        &tl.format_timecode_fps(tl.playhead),
    );

    // 3. Transport & Edit Bar (12 nodes)
    tree.button(NID_JUMP_START, l.btn_start, "Jump to Start", tl.playhead > 0, false);
    tree.button(NID_STEP_PREV, l.btn_prev, "Previous Frame", tl.playhead > 0, false);
    tree.button(
        NID_PLAY_PAUSE,
        l.btn_play,
        if state.playing { "Pause Playback" } else { "Play Sequence" },
        true,
        state.playing,
    );
    tree.button(
        NID_STEP_NEXT,
        l.btn_next,
        "Next Frame",
        tl.playhead + 1 < total,
        false,
    );
    tree.button(
        NID_JUMP_END,
        l.btn_end,
        "Jump to End",
        tl.playhead + 1 < total,
        false,
    );
    tree.button(NID_SPLIT, l.btn_split, "Split Clip at Playhead", tl.clips.len() < MAX_CLIPS, false);
    tree.button(NID_TRIM_IN_DEC, l.btn_trim_in_dec, "Trim In Earlier", sel_clip.is_some(), false);
    tree.button(NID_TRIM_IN_INC, l.btn_trim_in_inc, "Trim In Later", sel_clip.is_some(), false);
    tree.button(NID_TRIM_OUT_DEC, l.btn_trim_out_dec, "Trim Out Shorter", sel_clip.is_some(), false);
    tree.button(NID_TRIM_OUT_INC, l.btn_trim_out_inc, "Trim Out Longer", sel_clip.is_some(), false);
    tree.button(NID_DELETE_CLIP, l.btn_del_clip, "Delete Selected Clip", tl.clips.len() > 1, false);
    tree.checkbox(NID_LOOP_TOGGLE, l.btn_loop, "Loop Playback", tl.loop_playback, true);

    // 4. Color Grading Controls (15 nodes)
    tree.button(
        NID_GRADE_RESET,
        l.btn_grade_reset,
        "Reset Color Grade",
        !tl.grade.is_identity(),
        false,
    );
    for (i, &(preset, rect)) in l.grade_preset_btns.iter().enumerate() {
        tree.button(
            NID_GRADE_PRESET_BASE + i as u32,
            rect,
            preset.label(),
            true,
            tl.grade.preset == preset,
        );
    }
    for (i, &(field, _, minus_r, plus_r)) in l.grade_rows.iter().enumerate() {
        let val = tl.grade.field_value_string(field);
        tree.push(
            NID_GRADE_DEC_BASE + i as u32,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            minus_r,
            &format!("{} -", field.label()),
            &val,
        );
        tree.push(
            NID_GRADE_INC_BASE + i as u32,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            plus_r,
            &format!("{} +", field.label()),
            &val,
        );
    }

    // 5. Clip Transitions (5 nodes)
    let active_tr = sel_clip.map(|c| c.transition_in);
    for (i, &(tr, rect)) in l.transition_btns.iter().enumerate() {
        tree.button(
            NID_TRANSITION_BASE + i as u32,
            rect,
            &format!("Transition: {}", tr.label()),
            sel_clip.is_some(),
            active_tr == Some(tr),
        );
    }

    // 6. Add Clips (6 nodes)
    let can_add = tl.clips.len() < MAX_CLIPS;
    for (i, &(preset, rect)) in l.add_clip_btns.iter().enumerate() {
        tree.button(NID_ADD_CLIP_BASE + i as u32, rect, preset.label(), can_add, false);
    }

    // 7. Timeline Scrubber & Track Toggles (4 nodes)
    {
        let scrub_val = format!("Frame {}/{} ({})", tl.playhead, total, tl.format_timecode(tl.playhead));
        tree.push(
            NID_RULER_SCRUB,
            Role::Textbox,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE,
            l.timeline_ruler,
            "Timeline Playhead Scrubber",
            &scrub_val,
        );
    }
    tree.checkbox(NID_TOGGLE_V2, l.btn_toggle_v2, "V2 Overlay Visible", !tl.v2_hidden, true);
    tree.checkbox(NID_TOGGLE_V1, l.btn_toggle_v1, "V1 Video Visible", !tl.v1_hidden, true);
    tree.checkbox(NID_TOGGLE_A1, l.btn_toggle_a1, "A1 Audio Active", !tl.a1_muted, true);

    // 8. Timeline Clip Selector Items (up to 16 clips -> total <= 72 nodes, well below 96)
    for (slot, clip) in tl.clips.iter().take(SEMANTIC_CLIPS_MAX).enumerate() {
        let cr = l.clip_rect(clip, total);
        let is_sel = tl.selected_clip == Some(clip.id);
        let label = format!("{} ({})", clip.name, clip.track.code());
        let val = format!(
            "f{}..{} ({}f) {}",
            clip.start_frame,
            clip.end_frame(),
            clip.duration,
            clip.transition_in.short_label()
        );
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE;
        if is_sel {
            st |= ST_SELECTED;
        }
        tree.push(
            NID_CLIP_ITEM_BASE + slot as u32,
            Role::ListItem,
            st,
            cr,
            &label,
            &val,
        );
    }

    // 9. Status Bar (1 node)
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

pub fn handle_semantic_act(
    state: &mut AppState,
    _l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_NEW => match action {
            SemanticAction::Invoke => { state.new_blank_project(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_PROJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.save_project(fs) {
                    state.status = format!("Save .fproj failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_PROJ => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.load_project(fs) {
                    state.status = format!("Load .fproj failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_GIF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_gif(fs) {
                    state.status = format!("Export GIF failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_WAV => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_wav(fs) {
                    state.status = format!("Export WAV failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_png(fs) {
                    state.status = format!("Export PNG failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = state.export_pdf(fs) {
                    state.status = format!("Export PDF failed: {}", e);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => { state.undo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => { state.redo(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEMO => match action {
            SemanticAction::Invoke => { state.reset_showcase(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Filename;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                state.set_filename(v);
                state.status = format!("Filename set to {}", state.filename);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREVIEW => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Timeline;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(cmd) => {
                if state.execute_semantic_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JUMP_START => match action {
            SemanticAction::Invoke => { state.jump_start(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STEP_PREV => match action {
            SemanticAction::Invoke => { state.step_prev(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_PAUSE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => { state.toggle_play(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STEP_NEXT => match action {
            SemanticAction::Invoke => { state.step_next(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_JUMP_END => match action {
            SemanticAction::Invoke => { state.jump_end(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SPLIT => match action {
            SemanticAction::Invoke => { state.split_at_playhead(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRIM_IN_DEC => match action {
            SemanticAction::Invoke => { state.trim_in(-2); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRIM_IN_INC => match action {
            SemanticAction::Invoke => { state.trim_in(2); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRIM_OUT_DEC => match action {
            SemanticAction::Invoke => { state.trim_out(-2); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRIM_OUT_INC => match action {
            SemanticAction::Invoke => { state.trim_out(2); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DELETE_CLIP => match action {
            SemanticAction::Invoke => { state.delete_selected_clip(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOOP_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.timeline.loop_playback = !state.timeline.loop_playback;
                state.status = if state.timeline.loop_playback {
                    String::from("Loop playback enabled")
                } else {
                    String::from("Loop playback disabled")
                };
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRADE_RESET => match action {
            SemanticAction::Invoke => { state.reset_grade(); SemanticOutcome::Ok }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_GRADE_PRESET_BASE..NID_GRADE_PRESET_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_GRADE_PRESET_BASE) as usize;
                state.apply_grade_preset(GradePreset::PRESETS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_GRADE_DEC_BASE..NID_GRADE_DEC_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_GRADE_DEC_BASE) as usize;
                state.step_grade(GradeField::ALL[idx], -10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_GRADE_INC_BASE..NID_GRADE_INC_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_GRADE_INC_BASE) as usize;
                state.step_grade(GradeField::ALL[idx], 10);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TRANSITION_BASE..NID_TRANSITION_BASE + 5).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_TRANSITION_BASE) as usize;
                state.set_transition(TransitionKind::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ADD_CLIP_BASE..NID_ADD_CLIP_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke => {
                let idx = (id - NID_ADD_CLIP_BASE) as usize;
                state.add_clip(AddClipPreset::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RULER_SCRUB => match action {
            SemanticAction::SetValue(s) => {
                if let Ok(frame) = s.trim().parse::<u32>() {
                    state.scrub_to(frame);
                    state.status = format!("Scrubbed to frame {}", state.timeline.playhead);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke | SemanticAction::Focus => {
                state.focus = FocusArea::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_V2 => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_track(TrackId::V2);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_V1 => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_track(TrackId::V1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TOGGLE_A1 => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.toggle_track(TrackId::A1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_CLIP_ITEM_BASE..NID_CLIP_ITEM_BASE + SEMANTIC_CLIPS_MAX as u32).contains(&id) => {
            let slot = (id - NID_CLIP_ITEM_BASE) as usize;
            let Some(clip_id) = state.timeline.clips.get(slot).map(|c| c.id) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.timeline.select_clip(clip_id);
                    if let Some(c) = state.timeline.selected() {
                        state.status = format!(
                            "Selected '{}' ({} f{}..{})",
                            c.name,
                            c.track.code(),
                            c.start_frame,
                            c.end_frame()
                        );
                    }
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
