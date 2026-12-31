//! ReelStudio — OS-Native Semantic Control v3 tree builder (`<= 96` nodes, `NID_APP_CTL` id=1,
//! `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` + `parent_id`, full `CAP_*` bits,
//! declarative `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` router supporting zero-coordinate
//! control of every tool, reframe, filter, safe-zone, caption/hook editor, beat-sync timeline,
//! and export pipeline.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, ReelDocument};
use crate::layout::{self, PHONE_SCREEN_RECT, RULER_RECT, STATUS_RECT, VIDEO_TRACK_RECT};
use crate::model::{
    beat_index_at, beat_ms, format_timecode_ms, BPM_PRESETS, ColorLook, FocusField, ReframePreset,
    SafeZone, TitlePosition, TitleTemplate, MAX_CLIPS, PAN_X_MAX, PAN_X_MIN, PAN_Y_MAX, PAN_Y_MIN,
    ZOOM_MAX, ZOOM_MIN,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` is reserved by app_semantic)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_GIF: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_EXPORT_SRT: u32 = 15;
pub const NID_EXPORT_FFMPEG: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_SAFE_BASE: u32 = 20; // 20..=23 (Shorts, Reels, TikTok, Off)
pub const NID_LOOP: u32 = 24;
pub const NID_RELOAD_DEMO: u32 = 25;
pub const NID_PLAY_PAUSE: u32 = 26;

pub const NID_REFRAME_BASE: u32 = 30; // 30..=33 (4 presets)
pub const NID_PAN_X_DEC: u32 = 34;
pub const NID_PAN_X_INC: u32 = 35;
pub const NID_PAN_Y_DEC: u32 = 36;
pub const NID_PAN_Y_INC: u32 = 37;
pub const NID_ZOOM_DEC: u32 = 38;
pub const NID_ZOOM_INC: u32 = 39;
pub const NID_LOOK_BASE: u32 = 40; // 40..=44 (5 color looks)
pub const NID_PAN_X_SLIDER: u32 = 45;
pub const NID_PAN_Y_SLIDER: u32 = 46;
pub const NID_ZOOM_SLIDER: u32 = 47;

pub const NID_HOOK_INPUT: u32 = 50;
pub const NID_CAPTION_INPUT: u32 = 51;
pub const NID_TEMPLATE_BASE: u32 = 52; // 52..=55 (4 templates)
pub const NID_POSITION_BASE: u32 = 56; // 56..=58 (3 positions)
pub const NID_PATH_INPUT: u32 = 59;

pub const NID_TL_START: u32 = 60;
pub const NID_TL_PREV: u32 = 61;
pub const NID_TL_NEXT: u32 = 62;
pub const NID_TL_ADD: u32 = 63;
pub const NID_TL_DUP: u32 = 64;
pub const NID_TL_DEL: u32 = 65;
pub const NID_TL_TRIM_SHORTER: u32 = 66;
pub const NID_TL_TRIM_LONGER: u32 = 67;
pub const NID_BPM_BASE: u32 = 68; // 68..=70 (110, 128, 140)
pub const NID_BEAT_SNAP: u32 = 71;
pub const NID_SNAP_CUT: u32 = 72;
pub const NID_TIMELINE_RULER: u32 = 73;
pub const NID_CLIPS_TRACK: u32 = 74;

pub const NID_CLIP_BASE: u32 = 80; // 80..=91 (up to 12 clips, parent = NID_CLIPS_TRACK)

pub const NID_STAGE: u32 = 110;
pub const NID_STATUS: u32 = 111;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "new", args: "", summary: "Create blank 9:16 vertical reel" },
    CommandSpec { verb: "demo", args: "", summary: "Reload 4-scene Launch Reel showcase" },
    CommandSpec { verb: "play", args: "[on|off|toggle]", summary: "Start, pause, or toggle preview playback" },
    CommandSpec { verb: "pause", args: "", summary: "Pause preview playback" },
    CommandSpec { verb: "loop", args: "[on|off|toggle]", summary: "Toggle or set loop playback" },
    CommandSpec { verb: "seek", args: "<ms|beat=N|start>", summary: "Seek playhead to ms, beat, or start" },
    CommandSpec { verb: "clip.select", args: "<1..N|prev|next>", summary: "Select timeline clip by index or step" },
    CommandSpec { verb: "clip.add", args: "", summary: "Add new scene clip to timeline" },
    CommandSpec { verb: "clip.dup", args: "", summary: "Duplicate active clip" },
    CommandSpec { verb: "clip.delete", args: "", summary: "Delete active clip (keeps >=1)" },
    CommandSpec { verb: "clip.trim", args: "<+N|-N|shorter|longer>", summary: "Trim active clip duration" },
    CommandSpec { verb: "clip.snap", args: "", summary: "Snap active clip cut to beat grid" },
    CommandSpec { verb: "bpm", args: "<60..220>", summary: "Set project BPM tempo" },
    CommandSpec { verb: "beat_snap", args: "[on|off|toggle]", summary: "Toggle or set beat-snap grid" },
    CommandSpec { verb: "safe_zone", args: "<shorts|reels|tiktok|off>", summary: "Set platform safe-zone overlay" },
    CommandSpec { verb: "reframe", args: "<center|track|left|right>", summary: "Set 16:9->9:16 reframe preset" },
    CommandSpec { verb: "pan", args: "x=<N> y=<N>", summary: "Set or adjust reframe pan (-100..100, -50..50)" },
    CommandSpec { verb: "zoom", args: "<+N|-N|=N|min|max>", summary: "Set or adjust reframe zoom (100..200%)" },
    CommandSpec { verb: "look", args: "<vivid|cyber|warm|bw|natural>", summary: "Apply color look LUT to clip" },
    CommandSpec { verb: "hook", args: "<TEXT>", summary: "Set active clip hook headline" },
    CommandSpec { verb: "caption", args: "<TEXT>", summary: "Set active clip caption subtitle" },
    CommandSpec { verb: "template", args: "<yellow|neon|glass|badge>", summary: "Set title overlay template" },
    CommandSpec { verb: "position", args: "<top|center|lower>", summary: "Set title overlay vertical position" },
    CommandSpec { verb: "path", args: "<PATH>", summary: "Set .reel.json project path" },
    CommandSpec { verb: "save", args: "[path]", summary: "Save .reel.json project" },
    CommandSpec { verb: "load", args: "[path]", summary: "Load .reel.json project" },
    CommandSpec { verb: "export.gif", args: "", summary: "Export animated GIF89a preview" },
    CommandSpec { verb: "export.png", args: "", summary: "Export 9:16 cover poster PNG" },
    CommandSpec { verb: "export.srt", args: "", summary: "Export synchronized SRT captions" },
    CommandSpec { verb: "export.ffmpeg", args: "", summary: "Export FFmpeg 1080x1920 script" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone edit" },
    CommandSpec { verb: "help", args: "", summary: "Summarize available ReelStudio commands" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic Control v3 schema metrics" },
    CommandSpec { verb: "status", args: "", summary: "Refresh reel, timeline, and reframe status" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ReelStudio.
pub fn schema_json(doc: &ReelDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("reelstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge inner domain log entries from `src` into `dst` (used when bridging
/// `dispatch_semantic_act_logged` with `doc.sem_log`).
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

/// Build the deterministic, bounded (`<= 96` nodes) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &ReelDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let clip = doc.active();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "C{}/{} {} | {}bpm | {} | {}% | {}",
        doc.active_clip + 1,
        doc.project.clips.len(),
        format_timecode_ms(doc.playhead_ms),
        doc.project.bpm,
        doc.project.safe_zone.short_label(),
        clip.zoom_pct,
        if doc.playing { "PLAY" } else { "PAUSED" },
    );
    tree.app_control(layout::app_control_rect(), "ReelStudio Control", &ctl_summary);

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Vertical Reel", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.reel.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.reel.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a Preview", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export 9:16 Cover Poster PNG", true, false);
    tree.button(NID_EXPORT_SRT, layout::export_srt_rect(), "Export Synchronized SRT Captions", true, false);
    tree.button(NID_EXPORT_FFMPEG, layout::export_ffmpeg_rect(), "Export FFmpeg 1080x1920 Render Script", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    for (i, sz) in SafeZone::ALL.iter().copied().enumerate() {
        let lbl = format!("Safe-Zone: {}", sz.name());
        tree.button(
            NID_SAFE_BASE + i as u32,
            layout::safe_zone_rect(i),
            &lbl,
            true,
            doc.project.safe_zone == sz,
        );
    }

    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.project.loop_playback, true);
    tree.button(NID_RELOAD_DEMO, layout::demo_rect(), "Reload Launch Reel Showcase", true, false);
    let play_lbl = if doc.playing { "Pause Preview (Space)" } else { "Play Preview (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Panel — 16:9 -> 9:16 Reframe Sliders, Buttons & Color Looks
    for (i, pr) in ReframePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Reframe Preset: {}", pr.name());
        tree.button(
            NID_REFRAME_BASE + i as u32,
            layout::reframe_preset_rect(i),
            &lbl,
            true,
            clip.reframe == pr,
        );
    }
    tree.slider(
        NID_PAN_X_SLIDER,
        layout::pan_x_track_rect(),
        "Horizontal Pan",
        &format!("{:+}%", clip.pan_x),
        true,
        false,
    );
    tree.button(
        NID_PAN_X_DEC,
        layout::pan_x_dec_rect(),
        &format!("Horizontal Pan Left ({:+}%)", clip.pan_x),
        clip.pan_x > PAN_X_MIN,
        false,
    );
    tree.button(
        NID_PAN_X_INC,
        layout::pan_x_inc_rect(),
        &format!("Horizontal Pan Right ({:+}%)", clip.pan_x),
        clip.pan_x < PAN_X_MAX,
        false,
    );
    tree.slider(
        NID_PAN_Y_SLIDER,
        layout::pan_y_track_rect(),
        "Vertical Pan",
        &format!("{:+}%", clip.pan_y),
        true,
        false,
    );
    tree.button(
        NID_PAN_Y_DEC,
        layout::pan_y_dec_rect(),
        &format!("Vertical Pan Up ({:+}%)", clip.pan_y),
        clip.pan_y > PAN_Y_MIN,
        false,
    );
    tree.button(
        NID_PAN_Y_INC,
        layout::pan_y_inc_rect(),
        &format!("Vertical Pan Down ({:+}%)", clip.pan_y),
        clip.pan_y < PAN_Y_MAX,
        false,
    );
    tree.slider(
        NID_ZOOM_SLIDER,
        layout::zoom_track_rect(),
        "Reframe Zoom",
        &format!("{}%", clip.zoom_pct),
        true,
        false,
    );
    tree.button(
        NID_ZOOM_DEC,
        layout::zoom_dec_rect(),
        &format!("Reframe Zoom Out ({}%)", clip.zoom_pct),
        clip.zoom_pct > ZOOM_MIN,
        false,
    );
    tree.button(
        NID_ZOOM_INC,
        layout::zoom_inc_rect(),
        &format!("Reframe Zoom In ({}%)", clip.zoom_pct),
        clip.zoom_pct < ZOOM_MAX,
        false,
    );

    for (i, look) in ColorLook::ALL.iter().copied().enumerate() {
        let lbl = format!("Color Look: {}", look.name());
        tree.button(
            NID_LOOK_BASE + i as u32,
            layout::color_look_rect(i),
            &lbl,
            true,
            clip.look == look,
        );
    }

    // 3. Right Panel — Hook Titles, Captions & Project Path (10 interactive controls)
    tree.textbox(
        NID_HOOK_INPUT,
        layout::hook_input_rect(),
        "Hook Headline",
        &clip.hook_text,
        doc.focus == FocusField::HookText,
    );
    tree.textbox(
        NID_CAPTION_INPUT,
        layout::caption_input_rect(),
        "Caption Subtitle",
        &clip.caption_text,
        doc.focus == FocusField::CaptionText,
    );
    for (i, tpl) in TitleTemplate::ALL.iter().copied().enumerate() {
        let lbl = format!("Title Template: {}", tpl.name());
        tree.button(
            NID_TEMPLATE_BASE + i as u32,
            layout::template_rect(i),
            &lbl,
            true,
            clip.template == tpl,
        );
    }
    for (i, pos) in TitlePosition::ALL.iter().copied().enumerate() {
        let lbl = format!("Overlay Position: {}", pos.name());
        tree.button(
            NID_POSITION_BASE + i as u32,
            layout::position_rect(i),
            &lbl,
            true,
            clip.position == pos,
        );
    }
    tree.textbox(
        NID_PATH_INPUT,
        layout::project_path_rect(),
        "Project File Path",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    // 4. Bottom Beat-Sync Multi-Track Timeline (controls + ruler slider + clips scrollarea + clip rows)
    tree.button(NID_TL_START, layout::tl_start_rect(), "Jump to Start", doc.playhead_ms > 0, false);
    tree.button(NID_TL_PREV, layout::tl_prev_rect(), "Previous Clip", doc.active_clip > 0, false);
    tree.button(
        NID_TL_NEXT,
        layout::tl_next_rect(),
        "Next Clip",
        doc.active_clip + 1 < doc.project.clips.len(),
        false,
    );
    tree.button(
        NID_TL_ADD,
        layout::tl_add_rect(),
        "Add Scene Clip",
        doc.project.clips.len() < MAX_CLIPS,
        false,
    );
    tree.button(
        NID_TL_DUP,
        layout::tl_dup_rect(),
        "Duplicate Clip",
        doc.project.clips.len() < MAX_CLIPS,
        false,
    );
    tree.button(
        NID_TL_DEL,
        layout::tl_del_rect(),
        "Delete Clip",
        doc.project.clips.len() > 1,
        false,
    );
    tree.button(NID_TL_TRIM_SHORTER, layout::tl_trim_shorter_rect(), "Trim Clip Shorter", true, false);
    tree.button(NID_TL_TRIM_LONGER, layout::tl_trim_longer_rect(), "Trim Clip Longer", true, false);

    for (i, &bpm) in BPM_PRESETS.iter().enumerate() {
        tree.button(
            NID_BPM_BASE + i as u32,
            layout::bpm_rect(i),
            &format!("Tempo {bpm} BPM"),
            true,
            doc.project.bpm == bpm,
        );
    }
    tree.checkbox(
        NID_BEAT_SNAP,
        layout::beat_snap_rect(),
        "Beat-Snap Grid",
        doc.project.beat_snap,
        true,
    );
    tree.button(
        NID_SNAP_CUT,
        layout::snap_cut_rect(),
        "Align Clip Cut to Beat Grid",
        true,
        false,
    );

    let ruler_val = format!(
        "{} / {} (B{} @{}bpm)",
        format_timecode_ms(doc.playhead_ms),
        format_timecode_ms(doc.project.total_duration_ms()),
        beat_index_at(doc.playhead_ms, doc.project.bpm),
        doc.project.bpm,
    );
    tree.push(
        NID_TIMELINE_RULER,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_SCROLL,
        RULER_RECT,
        "Timeline Playhead",
        &ruler_val,
    );

    let track_val = format!(
        "{} clips (active C{})",
        doc.project.clips.len(),
        doc.active_clip + 1
    );
    tree.scrollarea(NID_CLIPS_TRACK, VIDEO_TRACK_RECT, "Timeline Clips Track", &track_val);

    for (i, c) in doc.project.clips.iter().enumerate().take(MAX_CLIPS) {
        let val = format!(
            "{} | {} | {}",
            format_timecode_ms(c.duration_ms),
            c.look.short_label(),
            c.template.name()
        );
        tree.list_item_in(
            NID_CLIP_BASE + i as u32,
            NID_CLIPS_TRACK,
            layout::clip_bar_rect(&doc.project, i),
            &c.name,
            &val,
            doc.active_clip == i,
        );
    }

    // 5. Center 9:16 Vertical Stage Canvas & Status Bar
    let stage_val = format!(
        "9:16 {} | C{}/{} {} | B{} @{}bpm | Pan({:+},{:+}) {}% | {} | {}",
        format_timecode_ms(doc.playhead_ms),
        doc.active_clip + 1,
        doc.project.clips.len(),
        clip.name,
        beat_index_at(doc.playhead_ms, doc.project.bpm),
        doc.project.bpm,
        clip.pan_x,
        clip.pan_y,
        clip.zoom_pct,
        clip.look.short_label(),
        doc.project.safe_zone.short_label(),
    );
    let mut stage_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        stage_st |= ST_FOCUSED;
    }
    tree.push(
        NID_STAGE,
        Role::Canvas,
        stage_st,
        PHONE_SCREEN_RECT,
        "9:16 Vertical Video Stage",
        &stage_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_mode(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!current)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_safe_zone(arg: &str) -> Option<SafeZone> {
    let s = arg.trim();
    if let Some(sz) = SafeZone::from_key(&s.to_ascii_lowercase()) {
        return Some(sz);
    }
    match s.to_ascii_lowercase().as_str() {
        "yt" | "youtube" | "0" => Some(SafeZone::YouTubeShorts),
        "ig" | "instagram" | "1" => Some(SafeZone::InstagramReels),
        "tt" | "2" => Some(SafeZone::TikTok),
        "none" | "3" => Some(SafeZone::Off),
        _ => None,
    }
}

fn parse_reframe(arg: &str) -> Option<ReframePreset> {
    let s = arg.trim().to_ascii_lowercase();
    if let Some(r) = ReframePreset::from_key(&s) {
        return Some(r);
    }
    match s.as_str() {
        "center" | "auto" | "0" => Some(ReframePreset::AutoCenter),
        "track" | "pan" | "1" => Some(ReframePreset::PanTrack),
        "left" | "2" => Some(ReframePreset::LeftFocus),
        "right" | "3" => Some(ReframePreset::RightFocus),
        _ => None,
    }
}

fn parse_look(arg: &str) -> Option<ColorLook> {
    let s = arg.trim().to_ascii_lowercase();
    if let Some(l) = ColorLook::from_key(&s) {
        return Some(l);
    }
    match s.as_str() {
        "0" => Some(ColorLook::Vivid),
        "1" => Some(ColorLook::Cyber),
        "warm" | "film" | "2" => Some(ColorLook::WarmFilm),
        "bw" | "mono" | "grayscale" | "3" => Some(ColorLook::HighContrastBw),
        "4" => Some(ColorLook::Natural),
        _ => None,
    }
}

fn parse_template(arg: &str) -> Option<TitleTemplate> {
    let s = arg.trim().to_ascii_lowercase();
    if let Some(t) = TitleTemplate::from_key(&s) {
        return Some(t);
    }
    match s.as_str() {
        "yellow" | "impact" | "0" => Some(TitleTemplate::ImpactYellow),
        "neon" | "pill" | "1" => Some(TitleTemplate::NeonPill),
        "glass" | "minimal" | "2" => Some(TitleTemplate::MinimalGlass),
        "badge" | "game" | "3" => Some(TitleTemplate::GameBadge),
        _ => None,
    }
}

fn parse_position(arg: &str) -> Option<TitlePosition> {
    let s = arg.trim().to_ascii_lowercase();
    if let Some(p) = TitlePosition::from_key(&s) {
        return Some(p);
    }
    match s.as_str() {
        "0" => Some(TitlePosition::Top),
        "mid" | "middle" | "1" => Some(TitlePosition::Center),
        "lower" | "bottom" | "2" => Some(TitlePosition::LowerThird),
        _ => None,
    }
}

fn handle_playhead_adjust(doc: &mut ReelDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = doc.project.total_duration_ms().saturating_sub(1);
    let step = if doc.project.beat_snap {
        beat_ms(doc.project.bpm) as i32
    } else {
        250
    };
    if verb_eq(s, "start") || verb_eq(s, "home") || verb_eq(s, "top") {
        doc.jump_to_start();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "end") || verb_eq(s, "bottom") {
        doc.seek_ms(total, false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "up") || verb_eq(s, "prev") {
        let next = (doc.playhead_ms as i32 - step).clamp(0, total as i32) as u32;
        doc.seek_ms(next, false);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") || verb_eq(s, "next") {
        let next = (doc.playhead_ms as i32 + step).clamp(0, total as i32) as u32;
        doc.seek_ms(next, false);
        return SemanticOutcome::Ok;
    }
    if let Some(beat_s) = parse_kv_arg(s, "beat").or_else(|| s.strip_prefix("beat:")) {
        if let Ok(beat_num) = beat_s.trim().parse::<u32>() {
            let b = beat_ms(doc.project.bpm);
            let ms = beat_num.saturating_sub(1).saturating_mul(b);
            doc.seek_ms(ms, false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    let clean = s.strip_suffix("ms").unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, doc.playhead_ms as i32, step, 0, total as i32) else {
        return SemanticOutcome::Unsupported;
    };
    doc.seek_ms(next.max(0) as u32, false);
    SemanticOutcome::Ok
}

fn handle_stage_scroll(doc: &mut ReelDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") {
        doc.adjust_pan_x(-10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.adjust_pan_x(10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "up") {
        doc.adjust_pan_y(-5);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.adjust_pan_y(5);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.adjust_zoom(10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.adjust_zoom(-10);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "center") {
        doc.set_pan_x(0);
        doc.set_pan_y(0);
        return SemanticOutcome::Ok;
    }
    let dx = parse_kv_arg(s, "dx");
    let dy = parse_kv_arg(s, "dy");
    if dx.is_some() || dy.is_some() {
        if let Some(xs) = dx {
            let Ok(v) = xs.parse::<i32>() else { return SemanticOutcome::Unsupported; };
            doc.adjust_pan_x(v);
        }
        if let Some(ys) = dy {
            let Ok(v) = ys.parse::<i32>() else { return SemanticOutcome::Unsupported; };
            doc.adjust_pan_y(v);
        }
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_clips_scroll(doc: &mut ReelDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || doc.project.clips.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let last = doc.project.clips.len() - 1;
    if verb_eq(s, "prev") || verb_eq(s, "up") || verb_eq(s, "left") {
        doc.prev_clip();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "next") || verb_eq(s, "down") || verb_eq(s, "right") {
        doc.next_clip();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "first") {
        doc.select_clip(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "last") {
        doc.select_clip(last);
        return SemanticOutcome::Ok;
    }
    if let Some(next) = parse_adjust_delta(s, doc.active_clip as i32, 1, 0, last as i32) {
        doc.select_clip(next.max(0) as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `ReelDocument` and `FsBackend`.
pub fn execute_command(
    doc: &mut ReelDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "new") {
        doc.new_blank_project();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "new", "project", "blank 9:16");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "demo") || verb_eq(verb, "reload") {
        doc.reload_showcase();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "demo", "project", "showcase");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "play") {
        let Some(next) = parse_bool_mode(args, doc.playing) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.play", args, "expected on|off|toggle");
            return SemanticOutcome::Unsupported;
        };
        if next != doc.playing {
            doc.toggle_play();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "play", "transport", if doc.playing { "playing" } else { "paused" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pause") {
        if doc.playing {
            doc.toggle_play();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pause", "transport", "paused");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "loop") {
        let Some(next) = parse_bool_mode(args, doc.project.loop_playback) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.loop", args, "expected on|off|toggle");
            return SemanticOutcome::Unsupported;
        };
        if next != doc.project.loop_playback {
            doc.toggle_loop();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "loop", "transport", if doc.project.loop_playback { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "seek") {
        let out = handle_playhead_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "seek", "playhead", &format!("{}ms", doc.playhead_ms));
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.seek", args, "invalid seek target");
        }
        return out;
    }
    if verb_eq(verb, "clip.select") {
        let a = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        if verb_eq(a, "prev") {
            doc.prev_clip();
        } else if verb_eq(a, "next") {
            doc.next_clip();
        } else if let Ok(n) = a.parse::<usize>() {
            // Accept 1-based (`1..=len`) or `0` for first clip
            let idx = if n == 0 { 0 } else { n - 1 };
            if idx >= doc.project.clips.len() {
                doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.clip.select", a, "clip index out of range");
                return SemanticOutcome::Unsupported;
            }
            doc.select_clip(idx);
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.clip.select", a, "expected clip index or prev|next");
            return SemanticOutcome::Unsupported;
        }
        let clip_name = doc.active().name.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.select", &clip_name, &format!("C{}", doc.active_clip + 1));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clip.add") {
        doc.add_clip();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.add", "timeline", &format!("{} clips", doc.project.clips.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clip.dup") || verb_eq(verb, "clip.duplicate") {
        doc.duplicate_active_clip();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.dup", "timeline", &format!("{} clips", doc.project.clips.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clip.delete") || verb_eq(verb, "clip.del") {
        doc.delete_active_clip();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.delete", "timeline", &format!("{} clips", doc.project.clips.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clip.trim") {
        let a = args.trim();
        let steps = if verb_eq(a, "shorter") || verb_eq(a, "dec") {
            -1
        } else if verb_eq(a, "longer") || verb_eq(a, "inc") {
            1
        } else if let Ok(n) = a.parse::<i32>() {
            if n == 0 {
                return SemanticOutcome::Unsupported;
            }
            n.clamp(-16, 16)
        } else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.clip.trim", a, "expected +N|-N|shorter|longer");
            return SemanticOutcome::Unsupported;
        };
        doc.trim_active_clip(steps);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.trim", "timeline", &format!("{}ms", doc.active().duration_ms));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "clip.snap") {
        doc.snap_active_clip_to_beat();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "clip.snap", "timeline", &format!("{}ms", doc.active().duration_ms));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "bpm") {
        let val = parse_kv_arg(args, "bpm").unwrap_or(args).trim();
        let Ok(bpm) = val.parse::<u16>() else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.bpm", val, "expected integer 60..220");
            return SemanticOutcome::Unsupported;
        };
        if !(60..=220).contains(&bpm) {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.bpm", val, "bpm out of range 60..220");
            return SemanticOutcome::Unsupported;
        }
        doc.set_bpm(bpm);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "bpm", "tempo", &format!("{}bpm", doc.project.bpm));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "beat_snap") {
        let Some(next) = parse_bool_mode(args, doc.project.beat_snap) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.beat_snap", args, "expected on|off|toggle");
            return SemanticOutcome::Unsupported;
        };
        if next != doc.project.beat_snap {
            doc.toggle_beat_snap();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "beat_snap", "timeline", if doc.project.beat_snap { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "safe_zone") {
        let val = parse_kv_arg(args, "mode").unwrap_or(args);
        let Some(sz) = parse_safe_zone(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.safe_zone", val, "expected shorts|reels|tiktok|off");
            return SemanticOutcome::Unsupported;
        };
        doc.set_safe_zone(sz);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "safe_zone", "overlay", sz.key());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "reframe") {
        let val = parse_kv_arg(args, "preset").unwrap_or(args);
        let Some(pr) = parse_reframe(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.reframe", val, "expected center|track|left|right");
            return SemanticOutcome::Unsupported;
        };
        doc.set_reframe_preset(pr);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "reframe", "clip", pr.key());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pan") {
        let x_kv = parse_kv_arg(args, "x");
        let y_kv = parse_kv_arg(args, "y");
        let dx_kv = parse_kv_arg(args, "dx");
        let dy_kv = parse_kv_arg(args, "dy");
        if x_kv.is_some() || y_kv.is_some() || dx_kv.is_some() || dy_kv.is_some() {
            if let Some(xs) = x_kv {
                let Ok(nx) = xs.trim().trim_start_matches('=').parse::<i32>() else {
                    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.pan", xs, "invalid pan x");
                    return SemanticOutcome::Unsupported;
                };
                doc.set_pan_x(nx);
            }
            if let Some(ys) = y_kv {
                let Ok(ny) = ys.trim().trim_start_matches('=').parse::<i32>() else {
                    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.pan", ys, "invalid pan y");
                    return SemanticOutcome::Unsupported;
                };
                doc.set_pan_y(ny);
            }
            if let Some(dxs) = dx_kv {
                let Ok(dx) = dxs.trim().parse::<i32>() else {
                    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.pan", dxs, "invalid pan dx");
                    return SemanticOutcome::Unsupported;
                };
                doc.adjust_pan_x(dx);
            }
            if let Some(dys) = dy_kv {
                let Ok(dy) = dys.trim().parse::<i32>() else {
                    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.pan", dys, "invalid pan dy");
                    return SemanticOutcome::Unsupported;
                };
                doc.adjust_pan_y(dy);
            }
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pan", "reframe", &format!("({:+},{:+})", doc.active().pan_x, doc.active().pan_y));
            return SemanticOutcome::Ok;
        }
        let mut parts = args.split(|c: char| c.is_whitespace() || c == ',').filter(|p| !p.is_empty());
        let (Some(xs), Some(ys)) = (parts.next(), parts.next()) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.pan", args, "expected x=<N> y=<N> or <x> <y>");
            return SemanticOutcome::Unsupported;
        };
        let (Ok(nx), Ok(ny)) = (
            xs.trim().trim_start_matches('=').parse::<i32>(),
            ys.trim().trim_start_matches('=').parse::<i32>(),
        ) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.pan", args, "invalid pan values");
            return SemanticOutcome::Unsupported;
        };
        doc.set_pan_x(nx);
        doc.set_pan_y(ny);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pan", "reframe", &format!("({:+},{:+})", nx, ny));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "zoom") {
        let s = args.trim().strip_suffix('%').unwrap_or(args.trim()).trim();
        let Some(next) = parse_adjust_delta(s, doc.active().zoom_pct, 10, ZOOM_MIN, ZOOM_MAX) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.zoom", args, "expected +N|-N|=N|min|max");
            return SemanticOutcome::Unsupported;
        };
        doc.set_zoom_pct(next);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "zoom", "reframe", &format!("{}%", next));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "look") {
        let val = parse_kv_arg(args, "look").unwrap_or(args);
        let Some(look) = parse_look(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.look", val, "expected vivid|cyber|warm|bw|natural");
            return SemanticOutcome::Unsupported;
        };
        doc.set_color_look(look);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "look", "clip", look.key());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "hook") {
        let txt = parse_kv_arg(args, "text").unwrap_or_else(|| unquote(args));
        doc.set_hook_text(txt);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "hook", "clip", txt);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "caption") {
        let txt = parse_kv_arg(args, "text").unwrap_or_else(|| unquote(args));
        doc.set_caption_text(txt);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "caption", "clip", txt);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "template") {
        let val = parse_kv_arg(args, "template").unwrap_or(args);
        let Some(tpl) = parse_template(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.template", val, "expected yellow|neon|glass|badge");
            return SemanticOutcome::Unsupported;
        };
        doc.set_title_template(tpl);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "template", "clip", tpl.key());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "position") {
        let val = parse_kv_arg(args, "pos").unwrap_or(args);
        let Some(pos) = parse_position(val) else {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.position", val, "expected top|center|lower");
            return SemanticOutcome::Unsupported;
        };
        doc.set_title_position(pos);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "position", "clip", pos.key());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if p.is_empty() {
            doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.path", "", "path cannot be empty");
            return SemanticOutcome::Unsupported;
        }
        doc.project_path = String::from(p);
        doc.status = format!("Project path: {}", doc.project_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "path", "project", p);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if !p.is_empty() {
            doc.project_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or_else(|| unquote(args));
        if !p.is_empty() {
            doc.project_path = String::from(p);
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.gif") {
        if let Err(e) = doc.export_gif_to_fs(fs) {
            doc.status = format!("GIF export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.png") {
        if let Err(e) = doc.export_cover_png_to_fs(fs) {
            doc.status = format!("PNG export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.srt") {
        if let Err(e) = doc.export_srt_to_fs(fs) {
            doc.status = format!("SRT export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.ffmpeg") {
        if let Err(e) = doc.export_ffmpeg_to_fs(fs) {
            doc.status = format!("FFmpeg export failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "history", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "history", &doc.status);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push_str(", ");
            }
            verbs.push_str(c.verb);
        }
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "schema", &format!("{} cmds", COMMANDS.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} commands, {} bytes JSON (<= 8192)",
            COMMANDS.len(),
            js.len()
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "v3", &format!("{}B", js.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let c = doc.active();
        doc.status = format!(
            "{} | C{}/{} {} @{} ({}bpm) | Pan({:+},{:+}) {}% | {} | {}",
            doc.project.title,
            doc.active_clip + 1,
            doc.project.clips.len(),
            c.name,
            format_timecode_ms(doc.playhead_ms),
            doc.project.bpm,
            c.pan_x,
            c.pan_y,
            c.zoom_pct,
            c.look.short_label(),
            doc.project.safe_zone.short_label(),
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", "reelstudio", "ok");
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ReelDocument` and `FsBackend`.
/// Handles all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    doc: &mut ReelDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_NEW if is_click => {
            doc.new_blank_project();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GIF if is_click => {
            if let Err(e) = doc.export_gif_to_fs(fs) {
                doc.status = format!("GIF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_cover_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SRT if is_click => {
            if let Err(e) = doc.export_srt_to_fs(fs) {
                doc.status = format!("SRT export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_FFMPEG if is_click => {
            if let Err(e) = doc.export_ffmpeg_to_fs(fs) {
                doc.status = format!("FFmpeg export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        id if (NID_SAFE_BASE..NID_SAFE_BASE + SafeZone::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_SAFE_BASE) as usize;
            doc.set_safe_zone(SafeZone::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_REFRAME_BASE..NID_REFRAME_BASE + ReframePreset::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_REFRAME_BASE) as usize;
            doc.set_reframe_preset(ReframePreset::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_PAN_X_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let s = arg.trim().strip_suffix('%').unwrap_or(arg.trim()).trim();
                let Some(next) =
                    parse_adjust_delta(s, doc.active().pan_x, 10, PAN_X_MIN, PAN_X_MAX)
                else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_pan_x(next);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAN_Y_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let s = arg.trim().strip_suffix('%').unwrap_or(arg.trim()).trim();
                let Some(next) =
                    parse_adjust_delta(s, doc.active().pan_y, 5, PAN_Y_MIN, PAN_Y_MAX)
                else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_pan_y(next);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let s = arg.trim().strip_suffix('%').unwrap_or(arg.trim()).trim();
                let Some(next) =
                    parse_adjust_delta(s, doc.active().zoom_pct, 10, ZOOM_MIN, ZOOM_MAX)
                else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_zoom_pct(next);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAN_X_DEC if is_click => {
            doc.adjust_pan_x(-10);
            SemanticOutcome::Ok
        }
        NID_PAN_X_INC if is_click => {
            doc.adjust_pan_x(10);
            SemanticOutcome::Ok
        }
        NID_PAN_Y_DEC if is_click => {
            doc.adjust_pan_y(-5);
            SemanticOutcome::Ok
        }
        NID_PAN_Y_INC if is_click => {
            doc.adjust_pan_y(5);
            SemanticOutcome::Ok
        }
        NID_ZOOM_DEC if is_click => {
            doc.adjust_zoom(-10);
            SemanticOutcome::Ok
        }
        NID_ZOOM_INC if is_click => {
            doc.adjust_zoom(10);
            SemanticOutcome::Ok
        }
        id if (NID_LOOK_BASE..NID_LOOK_BASE + ColorLook::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_LOOK_BASE) as usize;
            doc.set_color_look(ColorLook::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_HOOK_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::HookText;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::HookText;
                doc.set_hook_text(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CAPTION_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::CaptionText;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::CaptionText;
                doc.set_caption_text(v);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TEMPLATE_BASE..NID_TEMPLATE_BASE + TitleTemplate::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_TEMPLATE_BASE) as usize;
            doc.set_title_template(TitleTemplate::ALL[idx]);
            SemanticOutcome::Ok
        }
        id if (NID_POSITION_BASE..NID_POSITION_BASE + TitlePosition::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_POSITION_BASE) as usize;
            doc.set_title_position(TitlePosition::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ProjectPath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                doc.focus = FocusField::ProjectPath;
                doc.project_path = String::from(v.trim());
                doc.status = format!("Project path: {}", doc.project_path);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TL_START if is_click => {
            doc.jump_to_start();
            SemanticOutcome::Ok
        }
        NID_TL_PREV if is_click => {
            doc.prev_clip();
            SemanticOutcome::Ok
        }
        NID_TL_NEXT if is_click => {
            doc.next_clip();
            SemanticOutcome::Ok
        }
        NID_TL_ADD if is_click => {
            doc.add_clip();
            SemanticOutcome::Ok
        }
        NID_TL_DUP if is_click => {
            doc.duplicate_active_clip();
            SemanticOutcome::Ok
        }
        NID_TL_DEL if is_click => {
            doc.delete_active_clip();
            SemanticOutcome::Ok
        }
        NID_TL_TRIM_SHORTER if is_click => {
            doc.trim_active_clip(-1);
            SemanticOutcome::Ok
        }
        NID_TL_TRIM_LONGER if is_click => {
            doc.trim_active_clip(1);
            SemanticOutcome::Ok
        }
        id if (NID_BPM_BASE..NID_BPM_BASE + BPM_PRESETS.len() as u32).contains(&id) && is_click => {
            let idx = (id - NID_BPM_BASE) as usize;
            doc.set_bpm(BPM_PRESETS[idx]);
            SemanticOutcome::Ok
        }
        NID_BEAT_SNAP if is_toggle => {
            doc.toggle_beat_snap();
            SemanticOutcome::Ok
        }
        NID_SNAP_CUT if is_click => {
            doc.snap_active_clip_to_beat();
            SemanticOutcome::Ok
        }
        NID_TIMELINE_RULER => match action {
            SemanticAction::Adjust(arg)
            | SemanticAction::SetValue(arg)
            | SemanticAction::Scroll(arg) => handle_playhead_adjust(doc, arg),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLIPS_TRACK => match action {
            SemanticAction::Scroll(dir) => handle_clips_scroll(doc, dir),
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_CLIP_BASE..NID_CLIP_BASE + MAX_CLIPS as u32).contains(&id) => {
            let idx = (id - NID_CLIP_BASE) as usize;
            if idx >= doc.project.clips.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_clip(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_STAGE => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.toggle_play();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => handle_stage_scroll(doc, dir),
            SemanticAction::Adjust(arg) => {
                let s = arg.trim().strip_suffix('%').unwrap_or(arg.trim()).trim();
                let Some(next) =
                    parse_adjust_delta(s, doc.active().zoom_pct, 10, ZOOM_MIN, ZOOM_MAX)
                else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_zoom_pct(next);
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                match apply_stage_command(doc, cmd) {
                    SemanticOutcome::Ok => SemanticOutcome::Ok,
                    _ => execute_command(doc, fs, cmd),
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

/// Direct zero-coordinate stage commands via `OP_SEMANTIC_ACT` `SetValue`/`Command` on `NID_STAGE`:
/// - `seek:<ms>` — seek playhead in milliseconds
/// - `beat:<1-based-beat>` — jump directly to beat marker
/// - `pan:<x>,<y>` — set reframe horizontal & vertical pan
/// - `zoom:<pct>` — set reframe zoom percentage (100..200)
fn apply_stage_command(doc: &mut ReelDocument, cmd: &str) -> SemanticOutcome {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix("seek:") {
        if let Ok(ms) = rest.trim().parse::<u32>() {
            doc.seek_ms(ms, false);
            return SemanticOutcome::Ok;
        }
    } else if let Some(rest) = trimmed.strip_prefix("beat:") {
        if let Ok(beat_num) = rest.trim().parse::<u32>() {
            let b = beat_ms(doc.project.bpm);
            let ms = beat_num.saturating_sub(1).saturating_mul(b);
            doc.seek_ms(ms, false);
            return SemanticOutcome::Ok;
        }
    } else if let Some(rest) = trimmed.strip_prefix("pan:") {
        let mut parts = rest.split(',');
        if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
            if let (Ok(px), Ok(py)) = (xs.trim().parse::<i32>(), ys.trim().parse::<i32>()) {
                doc.set_pan_x(px);
                doc.set_pan_y(py);
                return SemanticOutcome::Ok;
            }
        }
    } else if let Some(rest) = trimmed.strip_prefix("zoom:") {
        if let Ok(z) = rest.trim().parse::<i32>() {
            doc.set_zoom_pct(z);
            return SemanticOutcome::Ok;
        }
    }
    SemanticOutcome::Unsupported
}
