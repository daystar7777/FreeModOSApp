//! OS-Native Semantic Control v3 tree builder, declarative command schema,
//! bounded semantic logging integration, and `OP_SEMANTIC_ACT` dispatcher for FilmStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{
    parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, LogActor, Role, SemanticAction,
    SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{now_ms, AppState, FocusArea, Layout};
use crate::timeline::{AddClipPreset, GradeField, GradePreset, TrackId, TransitionKind, MAX_CLIPS};

// ============================================================================
// Stable Semantic Node IDs (`NID_APP_CTL = 1` is reserved)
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

// Color Grading Inspector (50..=65, sliders 120..=124)
pub const NID_GRADE_RESET: u32 = 50;
pub const NID_GRADE_PRESET_BASE: u32 = 51; // 51..=54 (4 presets)
pub const NID_GRADE_DEC_BASE: u32 = 56;    // 56..=60 (5 fields -)
pub const NID_GRADE_INC_BASE: u32 = 61;    // 61..=65 (5 fields +)
pub const NID_GRADE_SLIDER_BASE: u32 = 120; // 120..=124 (5 grade sliders)

// Transitions & Add Clips (70..=85)
pub const NID_TRANSITION_BASE: u32 = 70; // 70..=74 (5 transitions)
pub const NID_ADD_CLIP_BASE: u32 = 76;   // 76..=81 (6 clip types)

// Timeline Controls (90..=115)
pub const NID_RULER_SCRUB: u32 = 90;
pub const NID_TOGGLE_V2: u32 = 91;
pub const NID_TOGGLE_V1: u32 = 92;
pub const NID_TOGGLE_A1: u32 = 93;
pub const NID_TIMELINE_LIST: u32 = 94;
pub const NID_TRACK_V2: u32 = 95;
pub const NID_TRACK_V1: u32 = 96;
pub const NID_TRACK_A1: u32 = 97;
pub const NID_CLIP_ITEM_BASE: u32 = 100; // 100..=115 (up to 16 clip items)
pub const SEMANTIC_CLIPS_MAX: usize = 16;

// Status Bar (130)
pub const NID_STATUS: u32 = 130;

/// Complete declarative Semantic Control v3 command surface for FilmStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Create new blank sequence",
    },
    CommandSpec {
        verb: "reset_demo",
        args: "",
        summary: "Reload 4-clip cinematic showcase",
    },
    CommandSpec {
        verb: "play",
        args: "",
        summary: "Start sequence playback",
    },
    CommandSpec {
        verb: "pause",
        args: "",
        summary: "Pause sequence playback",
    },
    CommandSpec {
        verb: "toggle_play",
        args: "",
        summary: "Toggle play/pause",
    },
    CommandSpec {
        verb: "loop",
        args: "<on|off|toggle>",
        summary: "Toggle playback looping",
    },
    CommandSpec {
        verb: "scrub",
        args: "<frame|start|end|+N|-N>",
        summary: "Seek playhead to frame",
    },
    CommandSpec {
        verb: "step",
        args: "<prev|next|+N|-N>",
        summary: "Step playhead by frames",
    },
    CommandSpec {
        verb: "clip.select",
        args: "<id|slot|name>",
        summary: "Select clip on timeline",
    },
    CommandSpec {
        verb: "clip.add",
        args: "<color|gradient|title|shape|overlay|audio>",
        summary: "Append clip preset to timeline",
    },
    CommandSpec {
        verb: "clip.split",
        args: "",
        summary: "Razor-split clip at playhead",
    },
    CommandSpec {
        verb: "clip.trim_in",
        args: "<delta>",
        summary: "Trim selected clip In point",
    },
    CommandSpec {
        verb: "clip.trim_out",
        args: "<delta>",
        summary: "Trim selected clip Out point",
    },
    CommandSpec {
        verb: "clip.delete",
        args: "",
        summary: "Delete selected clip",
    },
    CommandSpec {
        verb: "clip.title",
        args: "<TEXT>",
        summary: "Update selected clip title text",
    },
    CommandSpec {
        verb: "transition",
        args: "<cut|crossfade|wipe_left|wipe_right|dip_black>",
        summary: "Set clip transition effect",
    },
    CommandSpec {
        verb: "track",
        args: "<v1|v2|a1> [on|off|toggle]",
        summary: "Show/hide video or mute/unmute audio",
    },
    CommandSpec {
        verb: "grade.preset",
        args: "<neutral|teal_orange|noir_bw|warm_vintage>",
        summary: "Apply color grading preset LUT",
    },
    CommandSpec {
        verb: "grade.set",
        args: "<exposure|contrast|saturation|temperature|vignette> <+N|-N|=N|N>",
        summary: "Adjust single color grade slider",
    },
    CommandSpec {
        verb: "grade",
        args: "<exp> <con> <sat> <temp> <vig>",
        summary: "Set all 5 color grade channels",
    },
    CommandSpec {
        verb: "grade.reset",
        args: "",
        summary: "Reset color grading to Neutral",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last timeline edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "filename",
        args: "<stem>",
        summary: "Set project/export filename stem",
    },
    CommandSpec {
        verb: "save",
        args: "[stem]",
        summary: "Save .fproj project file",
    },
    CommandSpec {
        verb: "load",
        args: "[stem]",
        summary: "Load .fproj project file",
    },
    CommandSpec {
        verb: "export",
        args: "<gif|wav|png|pdf>",
        summary: "Export GIF89a, WAV, PNG, or PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full sequence status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for FilmStudio Pro.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    app_semantic::format_schema_json("filmstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain log entries produced during a semantic action closure into the live logger.
#[allow(dead_code)]
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
            dst.record(
                e.ts_ms,
                e.node_id,
                e.act_id,
                e.kind,
                e.level,
                e.actor,
                e.sensitive,
                e.no_coalesce,
                &e.verb,
                &e.target,
                &e.detail,
            );
        }
    }
}

fn track_node_id(t: TrackId) -> u32 {
    match t {
        TrackId::V2 => NID_TRACK_V2,
        TrackId::V1 => NID_TRACK_V1,
        TrackId::A1 => NID_TRACK_A1,
    }
}

pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let tl = &state.timeline;
    let total = tl.total_frames();
    let sel_clip = tl.selected();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} | {} clips | Grade:{} | {}",
        tl.format_timecode_fps(tl.playhead),
        if state.playing { "Playing" } else { "Paused" },
        tl.clips.len(),
        tl.grade.preset.short_label(),
        state.filename
    );
    tree.app_control(l.app_control, "FilmStudio Control", &ctl_summary);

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

    // 2. Preview Viewport (`Role::Canvas`) & Timecode (2 nodes)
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
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_SET_VALUE
            | CAP_INVOKE;
        if state.focus == FocusArea::Timeline {
            st |= ST_FOCUSED;
        }
        tree.push(
            NID_PREVIEW,
            Role::Canvas,
            st,
            l.preview_viewport,
            "Video Composite Preview",
            &val,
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

    // 4. Color Grading Controls (15 buttons + 5 sliders)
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
    for (i, &(field, row_r, minus_r, plus_r)) in l.grade_rows.iter().enumerate() {
        let val = tl.grade.field_value_string(field);
        tree.slider(
            NID_GRADE_SLIDER_BASE + i as u32,
            row_r,
            field.label(),
            &val,
            true,
            false,
        );
        tree.push(
            NID_GRADE_DEC_BASE + i as u32,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
            minus_r,
            &format!("{} -", field.label()),
            &val,
        );
        tree.push(
            NID_GRADE_INC_BASE + i as u32,
            Role::Button,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE,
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

    // 7. Timeline Playhead Scrubber (`Role::Slider`), Track Toggles & Track Containers
    {
        let scrub_val = format!("Frame {}/{} ({})", tl.playhead, total, tl.format_timecode(tl.playhead));
        tree.push(
            NID_RULER_SCRUB,
            Role::Slider,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_SCROLL | CAP_INVOKE,
            l.timeline_ruler,
            "Timeline Playhead Scrubber",
            &scrub_val,
        );
    }
    tree.checkbox(NID_TOGGLE_V2, l.btn_toggle_v2, "V2 Overlay Visible", !tl.v2_hidden, true);
    tree.checkbox(NID_TOGGLE_V1, l.btn_toggle_v1, "V1 Video Visible", !tl.v1_hidden, true);
    tree.checkbox(NID_TOGGLE_A1, l.btn_toggle_a1, "A1 Audio Active", !tl.a1_muted, true);

    let tl_summary = format!("{} clips | {}f @ {} FPS", tl.clips.len(), total, tl.fps);
    tree.scrollarea(NID_TIMELINE_LIST, l.timeline_panel, "Multi-Track Timeline", &tl_summary);
    tree.push_child(
        NID_TRACK_V2,
        NID_TIMELINE_LIST,
        Role::List,
        ST_VISIBLE | ST_ENABLED,
        l.track_v2_lane,
        "V2 Overlay Track",
        if tl.v2_hidden { "Hidden" } else { "Visible" },
    );
    tree.push_child(
        NID_TRACK_V1,
        NID_TIMELINE_LIST,
        Role::List,
        ST_VISIBLE | ST_ENABLED,
        l.track_v1_lane,
        "V1 Video Track",
        if tl.v1_hidden { "Hidden" } else { "Visible" },
    );
    tree.push_child(
        NID_TRACK_A1,
        NID_TIMELINE_LIST,
        Role::List,
        ST_VISIBLE | ST_ENABLED,
        l.track_a1_lane,
        "A1 Audio Track",
        if tl.a1_muted { "Muted" } else { "Active" },
    );

    // 8. Timeline Clip Selector Items (parented under their track lane List)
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
        tree.list_item_in(
            NID_CLIP_ITEM_BASE + slot as u32,
            track_node_id(clip.track),
            cr,
            &label,
            &val,
            is_sel,
        );
    }

    // 9. Status Bar (1 node)
    tree.label_val(NID_STATUS, l.status_bar, "Status", &state.status);
    tree
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!cur)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_clip_preset(s: &str) -> Option<AddClipPreset> {
    let t = s.trim();
    if verb_eq(t, "color") {
        Some(AddClipPreset::Color)
    } else if verb_eq(t, "gradient") {
        Some(AddClipPreset::Gradient)
    } else if verb_eq(t, "title") {
        Some(AddClipPreset::Title)
    } else if verb_eq(t, "shape") {
        Some(AddClipPreset::Shape)
    } else if verb_eq(t, "overlay") || verb_eq(t, "pip") {
        Some(AddClipPreset::Overlay)
    } else if verb_eq(t, "audio") {
        Some(AddClipPreset::Audio)
    } else {
        None
    }
}

fn parse_grade_field(s: &str) -> Option<GradeField> {
    let t = s.trim();
    if verb_eq(t, "exposure") || verb_eq(t, "exp") {
        Some(GradeField::Exposure)
    } else if verb_eq(t, "contrast") || verb_eq(t, "con") {
        Some(GradeField::Contrast)
    } else if verb_eq(t, "saturation") || verb_eq(t, "sat") {
        Some(GradeField::Saturation)
    } else if verb_eq(t, "temperature") || verb_eq(t, "temp") {
        Some(GradeField::Temperature)
    } else if verb_eq(t, "vignette") || verb_eq(t, "vig") {
        Some(GradeField::Vignette)
    } else {
        None
    }
}

fn parse_grade_preset(s: &str) -> Option<GradePreset> {
    let t = s.trim();
    if verb_eq(t, "neutral") || t == "0" {
        Some(GradePreset::Neutral)
    } else if verb_eq(t, "teal_orange") || verb_eq(t, "cinema") || t == "1" {
        Some(GradePreset::CinemaTealOrange)
    } else if verb_eq(t, "noir_bw") || verb_eq(t, "noir") || t == "2" {
        Some(GradePreset::NoirBW)
    } else if verb_eq(t, "warm_vintage") || verb_eq(t, "vintage") || t == "3" {
        Some(GradePreset::WarmVintage)
    } else {
        None
    }
}

fn handle_playhead_adjust(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_f = state.timeline.total_frames().saturating_sub(1) as i32;
    let cur = state.timeline.playhead as i32;
    if verb_eq(s, "start") || verb_eq(s, "home") || verb_eq(s, "top") {
        state.jump_start();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "end") || verb_eq(s, "bottom") {
        state.jump_end();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") || verb_eq(s, "left") || verb_eq(s, "up") {
        state.step_prev();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "next") || verb_eq(s, "right") || verb_eq(s, "down") {
        state.step_next();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        let next = (cur - 12).clamp(0, max_f) as u32;
        state.scrub_to(next);
        state.status = format!("Scrubbed to frame {}", state.timeline.playhead);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        let next = (cur + 12).clamp(0, max_f) as u32;
        state.scrub_to(next);
        state.status = format!("Scrubbed to frame {}", state.timeline.playhead);
        return SemanticOutcome::Ok;
    }
    let Some(next) = parse_adjust_delta(s, cur, 1, 0, max_f) else {
        return SemanticOutcome::Unsupported;
    };
    state.scrub_to(next.max(0) as u32);
    state.status = format!("Scrubbed to frame {}", state.timeline.playhead);
    SemanticOutcome::Ok
}

fn handle_grade_adjust(state: &mut AppState, field: GradeField, raw: &str) -> SemanticOutcome {
    let cur = state.grade_field_value(field);
    let (lo, hi) = match field {
        GradeField::Vignette => (0, 100),
        _ => (-100, 100),
    };
    let Some(next) = parse_adjust_delta(raw.trim(), cur, 10, lo, hi) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_grade_field(field, next);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command against `AppState` and `FsBackend`.
pub fn execute_command(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let ts = now_ms();
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        state.sem_log.log_error(ts, NID_APP_CTL, "cmd.empty", "filmstudio", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "new") {
        state.new_blank_project();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "new", "sequence", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset_demo") || verb_eq(verb, "demo") {
        state.reset_showcase();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset_demo", "sequence", "showcase");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "play") {
        if !state.playing {
            state.toggle_play();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "play", "transport", "playing");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pause") {
        if state.playing {
            state.toggle_play();
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "pause", "transport", "paused");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "toggle_play") {
        state.toggle_play();
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "toggle_play",
            "transport",
            if state.playing { "playing" } else { "paused" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "loop") {
        let Some(v) = parse_bool_toggle(args, state.timeline.loop_playback) else {
            return SemanticOutcome::Unsupported;
        };
        state.timeline.loop_playback = v;
        state.status = String::from(if v { "Loop playback ON" } else { "Loop playback OFF" });
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "loop", "transport", if v { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scrub") {
        let out = handle_playhead_adjust(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "scrub",
                "playhead",
                &format!("f{}", state.timeline.playhead),
            );
        }
        return out;
    }

    if verb_eq(verb, "step") {
        let out = handle_playhead_adjust(state, args);
        if out == SemanticOutcome::Ok {
            state.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "step",
                "playhead",
                &format!("f{}", state.timeline.playhead),
            );
        }
        return out;
    }

    if verb_eq(verb, "clip.select") || verb_eq(verb, "select") {
        let q = unquote_if_wrapped(args);
        if q.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if let Ok(num) = q.parse::<u32>() {
            if state.timeline.clips.iter().any(|c| c.id == num) {
                state.timeline.select_clip(num);
                let name = state
                    .timeline
                    .selected()
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                state.status = format!("Selected clip #{num}: {name}");
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.select", &name, &format!("#{num}"));
                return SemanticOutcome::Ok;
            }
            if let Some(cid) = state.timeline.clips.get(num as usize).map(|c| c.id) {
                state.timeline.select_clip(cid);
                let name = state
                    .timeline
                    .selected()
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                state.status = format!("Selected slot {num}: {name}");
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.select", &name, &format!("slot={num}"));
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::NotFound;
        }
        if let Some(cid) = state
            .timeline
            .clips
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(q))
            .map(|c| c.id)
        {
            state.timeline.select_clip(cid);
            state.status = format!("Selected '{q}' (#{cid})");
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.select", q, &format!("#{cid}"));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::NotFound;
    }

    if verb_eq(verb, "clip.add") || verb_eq(verb, "add") {
        let Some(preset) = parse_clip_preset(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.add_clip(preset);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.add", preset.short_label(), &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clip.split") || verb_eq(verb, "split") {
        state.split_at_playhead();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.split", "playhead", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clip.trim_in") || verb_eq(verb, "trim_in") {
        let Ok(delta) = args.trim().parse::<i32>() else {
            return SemanticOutcome::Unsupported;
        };
        state.trim_in(delta);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.trim_in", "clip", &format!("{delta:+}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clip.trim_out") || verb_eq(verb, "trim_out") {
        let Ok(delta) = args.trim().parse::<i32>() else {
            return SemanticOutcome::Unsupported;
        };
        state.trim_out(delta);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.trim_out", "clip", &format!("{delta:+}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clip.delete") || verb_eq(verb, "delete") {
        state.delete_selected_clip();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.delete", "clip", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clip.title") || verb_eq(verb, "title") {
        let text = unquote_if_wrapped(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.timeline.push_undo();
        if let Some(c) = state.timeline.selected_mut() {
            c.title_text = String::from(text);
            state.refresh_preview();
            state.status = format!("Updated clip title to '{text}'");
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.title", "clip", text);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "transition") {
        let Some(tr) = TransitionKind::from_code(&args.trim().to_ascii_lowercase()) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_transition(tr);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "transition", tr.label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "track") {
        let (tr_tok, mode_tok) = parse_command_line(args);
        let Some(tid) = TrackId::from_code(tr_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let cur_active = match tid {
            TrackId::V1 => !state.timeline.v1_hidden,
            TrackId::V2 => !state.timeline.v2_hidden,
            TrackId::A1 => !state.timeline.a1_muted,
        };
        let Some(want_active) = parse_bool_toggle(mode_tok, cur_active) else {
            return SemanticOutcome::Unsupported;
        };
        if want_active != cur_active {
            state.toggle_track(tid);
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "track",
            tid.code(),
            if want_active { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grade.preset") {
        let Some(preset) = parse_grade_preset(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.apply_grade_preset(preset);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "grade.preset", preset.short_label(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grade.set") {
        let (field_tok, val_tok) = parse_command_line(args);
        let Some(field) = parse_grade_field(field_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let out = handle_grade_adjust(state, field, val_tok);
        if out == SemanticOutcome::Ok {
            let val_s = state.timeline.grade.field_value_string(field);
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "grade.set", field.label(), &val_s);
        }
        return out;
    }

    if verb_eq(verb, "grade.reset") {
        state.reset_grade();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "grade.reset", "Neutral", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grade") {
        let vals: Vec<i16> = args
            .split_whitespace()
            .filter_map(|s| s.parse::<i16>().ok())
            .collect();
        if vals.len() == 5 {
            state.timeline.push_undo();
            state.timeline.grade.exposure = vals[0].clamp(-100, 100);
            state.timeline.grade.contrast = vals[1].clamp(-100, 100);
            state.timeline.grade.saturation = vals[2].clamp(-100, 100);
            state.timeline.grade.temperature = vals[3].clamp(-100, 100);
            state.timeline.grade.vignette = vals[4].clamp(0, 100) as u8;
            state.timeline.grade.preset = GradePreset::Custom;
            state.refresh_preview();
            state.status = String::from("Applied custom color grade");
            state.sem_log.log_cmd(ts, LogActor::Agent, 0, "grade", "custom", args);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "timeline", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "timeline", &state.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filename") {
        let stem = unquote_if_wrapped(args);
        if stem.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.set_filename(stem);
        state.status = format!("Filename set to {}", state.filename);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "filename", &state.filename.clone(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let stem = unquote_if_wrapped(args);
        if !stem.is_empty() {
            state.set_filename(stem);
        }
        match state.save_project(fs) {
            Ok(p) => {
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "save", &p, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                state.status = format!("Save .fproj failed: {e}");
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "load") {
        let stem = unquote_if_wrapped(args);
        if !stem.is_empty() {
            state.set_filename(stem);
        }
        match state.load_project(fs) {
            Ok(p) => {
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "load", &p, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                state.status = format!("Load .fproj failed: {e}");
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "export") {
        let fmt = args.trim();
        let res = if verb_eq(fmt, "gif") {
            state.export_gif(fs)
        } else if verb_eq(fmt, "wav") {
            state.export_wav(fs)
        } else if verb_eq(fmt, "png") {
            state.export_png(fs)
        } else if verb_eq(fmt, "pdf") {
            state.export_pdf(fs)
        } else {
            state.sem_log.log_error(ts, NID_APP_CTL, "export", fmt, "expected gif|wav|png|pdf");
            return SemanticOutcome::Unsupported;
        };
        match res {
            Ok(p) => {
                state.sem_log.log_cmd(ts, LogActor::Agent, 0, "export", fmt, &p);
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                state.status = format!("Export {fmt} failed: {e}");
                return SemanticOutcome::Ok;
            }
        }
    }

    if verb_eq(verb, "help") {
        state.status = format!(
            "Commands ({}): play pause scrub step clip.add clip.split clip.trim_in clip.trim_out transition track grade.preset grade.set save load export",
            COMMANDS.len()
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "filmstudio", "listed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let j = schema_json(state, l);
        state.status = format!(
            "Schema v3: {} commands, {} bytes JSON",
            COMMANDS.len(),
            j.len()
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "filmstudio", &format!("{}B", j.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let tl = &state.timeline;
        state.status = format!(
            "{} | {} | {} clips | Grade:{} | File:{}",
            tl.format_timecode_fps(tl.playhead),
            if state.playing { "Playing" } else { "Paused" },
            tl.clips.len(),
            tl.grade.preset.short_label(),
            state.filename
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "filmstudio", "refreshed");
        return SemanticOutcome::Ok;
    }

    state.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut AppState,
    l: &Layout,
    fs: &mut impl FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Invoke => execute_command(state, l, fs, "status"),
            SemanticAction::Focus => {
                state.focus = FocusArea::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_playhead_adjust(state, arg)
            }
            SemanticAction::SetValue(cmd) => {
                if state.execute_semantic_command(cmd) {
                    SemanticOutcome::Ok
                } else {
                    execute_command(state, l, fs, cmd)
                }
            }
            SemanticAction::Command(cmd) => execute_command(state, l, fs, cmd),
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
        id if (NID_GRADE_SLIDER_BASE..NID_GRADE_SLIDER_BASE + 5).contains(&id) => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let idx = (id - NID_GRADE_SLIDER_BASE) as usize;
                handle_grade_adjust(state, GradeField::ALL[idx], arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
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
            SemanticAction::SetValue(s) | SemanticAction::Adjust(s) | SemanticAction::Scroll(s) => {
                handle_playhead_adjust(state, s)
            }
            SemanticAction::Invoke | SemanticAction::Focus => {
                state.focus = FocusArea::Timeline;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_LIST => match action {
            SemanticAction::Scroll(s) | SemanticAction::Adjust(s) => {
                handle_playhead_adjust(state, s)
            }
            SemanticAction::Focus => {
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
