//! ScreenCraft — OS-Native Semantic Control v3 tree builder, command schema, and
//! `OP_SEMANTIC_ACT` router.
//! Exposes 73 bounded nodes (72 labeled interactive controls + status bar, `<= 120` max)
//! with unique non-zero IDs, `NID_APP_CTL = 1`, `Role::Canvas`, `Role::ScrollArea` with
//! `parent_id` hierarchy, strictly in-bounds rects, and direct stage/app commands.

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE,
    CAP_SCROLL, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::ScreenCraftDoc;
use crate::export::{
    DEFAULT_FRAME_PNG_PATH, DEFAULT_GIF_PATH, DEFAULT_MP4_SCRIPT_PATH, DEFAULT_PROJECT_PATH,
    DEFAULT_STRIP_PNG_PATH,
};
use crate::layout::{self, STAGE_IMG_RECT, STATUS_RECT};
use crate::model::{
    effective_zoom_pct, format_zoom_x, FocusField, FPS_OPTIONS, HUD_PRESETS, PADDING_OPTIONS,
    RADIUS_OPTIONS, SpeedMode, Wallpaper, ZOOM_PRESETS,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_IMPORT_PNG: u32 = 10;
pub const NID_CAPTURE_FRAME: u32 = 11;
pub const NID_SAVE_PROJECT: u32 = 12;
pub const NID_LOAD_PROJECT: u32 = 13;
pub const NID_EXPORT_GIF: u32 = 14;
pub const NID_EXPORT_PNG: u32 = 15;
pub const NID_EXPORT_STRIP: u32 = 16;
pub const NID_EXPORT_MP4: u32 = 17;
pub const NID_UNDO: u32 = 18;
pub const NID_REDO: u32 = 19;
pub const NID_RELOAD_DEMO: u32 = 20;
pub const NID_FPS_BASE: u32 = 21; // 21..=23 (8, 12, 15 FPS)
pub const NID_LOOP: u32 = 24;
pub const NID_PLAY_PAUSE: u32 = 25;

pub const NID_WALLPAPER_BASE: u32 = 30; // 30..=35 (6 wallpapers)
pub const NID_PADDING_BASE: u32 = 36; // 36..=39 (0, 16, 32, 48)
pub const NID_RADIUS_BASE: u32 = 40; // 40..=42 (0, 10, 18)
pub const NID_DROP_SHADOW: u32 = 43;
pub const NID_TITLE_CHROME: u32 = 44;
pub const NID_PROJECT_PATH: u32 = 45;

pub const NID_ZOOM_BASE: u32 = 50; // 50..=53 (100, 140, 180, 220%)
pub const NID_ZOOM_AUTO: u32 = 54;
pub const NID_CLICK_RIPPLE: u32 = 55;
pub const NID_CENTER_CURSOR: u32 = 56;
pub const NID_HUD_PRESET_BASE: u32 = 57; // 57..=60 (Off, Ctrl+S, Ctrl+K, Enter)
pub const NID_HUD_INPUT: u32 = 61;
pub const NID_TRIM_IN: u32 = 62;
pub const NID_TRIM_OUT: u32 = 63;
pub const NID_TRIM_FULL: u32 = 64;
pub const NID_SPEED_BASE: u32 = 65; // 65..=67 (0.5x, 1x, 2x)
pub const NID_IMPORT_PATH: u32 = 68;

pub const NID_FIRST_FRAME: u32 = 70;
pub const NID_PREV_FRAME: u32 = 71;
pub const NID_NEXT_FRAME: u32 = 72;
pub const NID_LAST_FRAME: u32 = 73;
pub const NID_DUP_FRAME: u32 = 74;
pub const NID_DEL_FRAME: u32 = 75;
pub const NID_MOVE_LEFT: u32 = 76;
pub const NID_MOVE_RIGHT: u32 = 77;
pub const NID_TIMELINE_STRIP: u32 = 79;

pub const NID_FRAME_CARD_BASE: u32 = 80; // 80..=89 (up to 10 visible frame cards)

pub const NID_STAGE: u32 = 100;
pub const NID_STATUS: u32 = 101;

/// Complete declarative Semantic Control v3 command surface for ScreenCraft.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "capture",
        args: "[label=<TEXT>]",
        summary: "Capture snapshot frame into timeline",
    },
    CommandSpec {
        verb: "import_png",
        args: "[path=<FILE>]",
        summary: "Import external PNG frame",
    },
    CommandSpec {
        verb: "frame",
        args: "<1..N|first|prev|next|last>",
        summary: "Select active timeline frame",
    },
    CommandSpec {
        verb: "frame.dup",
        args: "",
        summary: "Duplicate active frame",
    },
    CommandSpec {
        verb: "frame.del",
        args: "",
        summary: "Delete active frame",
    },
    CommandSpec {
        verb: "frame.move",
        args: "<left|right>",
        summary: "Reorder active frame on timeline",
    },
    CommandSpec {
        verb: "frame.label",
        args: "<TEXT>",
        summary: "Rename active frame label",
    },
    CommandSpec {
        verb: "cursor",
        args: "x=<0..383> y=<0..239>|center",
        summary: "Set cursor & zoom focus point",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|100..220|auto>",
        summary: "Set zoom keyframe or auto ease",
    },
    CommandSpec {
        verb: "ripple",
        args: "<on|off|toggle>",
        summary: "Toggle click-ripple halo",
    },
    CommandSpec {
        verb: "hud",
        args: "<TEXT|off>",
        summary: "Set keystroke HUD pill text",
    },
    CommandSpec {
        verb: "wallpaper",
        args: "<midnight|sunset|emerald|slate|indigo|none>",
        summary: "Select backdrop wallpaper",
    },
    CommandSpec {
        verb: "padding",
        args: "<0|16|32|48>",
        summary: "Set frame padding in px",
    },
    CommandSpec {
        verb: "radius",
        args: "<0|10|18>",
        summary: "Set corner radius in px",
    },
    CommandSpec {
        verb: "shadow",
        args: "<on|off|toggle>",
        summary: "Toggle drop shadow",
    },
    CommandSpec {
        verb: "chrome",
        args: "<on|off|toggle>",
        summary: "Toggle window title chrome",
    },
    CommandSpec {
        verb: "trim",
        args: "in=<1..N> out=<1..N>|in|out|full",
        summary: "Set or reset trim range",
    },
    CommandSpec {
        verb: "fps",
        args: "<8|12|15>",
        summary: "Set frame rate (delay)",
    },
    CommandSpec {
        verb: "speed",
        args: "<0.5x|1x|2x>",
        summary: "Set playback & export speed",
    },
    CommandSpec {
        verb: "loop",
        args: "<on|off|toggle>",
        summary: "Toggle playback looping",
    },
    CommandSpec {
        verb: "play",
        args: "",
        summary: "Start timeline preview playback",
    },
    CommandSpec {
        verb: "pause",
        args: "",
        summary: "Pause timeline preview playback",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "reload_demo",
        args: "",
        summary: "Reload 10-frame demo showcase",
    },
    CommandSpec {
        verb: "save",
        args: "[path=<FILE>]",
        summary: "Save .scraft.json project",
    },
    CommandSpec {
        verb: "load",
        args: "[path=<FILE>]",
        summary: "Load .scraft.json project",
    },
    CommandSpec {
        verb: "export_gif",
        args: "",
        summary: "Export animated GIF89a",
    },
    CommandSpec {
        verb: "export_png",
        args: "",
        summary: "Export current frame PNG",
    },
    CommandSpec {
        verb: "export_strip",
        args: "",
        summary: "Export trimmed PNG filmstrip",
    },
    CommandSpec {
        verb: "export_mp4",
        args: "",
        summary: "Export FFmpeg MP4 script",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh clip & frame status",
    },
];

/// File I/O telemetry returned by `handle_semantic_act_with_io` for Bounded Semantic Log v1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticIoLog {
    pub verb: &'static str,
    pub path: String,
    pub ok: bool,
    pub detail: String,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ScreenCraft.
pub fn schema_json(doc: &ScreenCraftDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("screencraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`73` nodes, `72` interactive controls) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &ScreenCraftDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root App Command Controller (NID_APP_CTL = 1)
    let eff = doc.current_effective_zoom();
    let ctl_summary = format!(
        "F{}/{} | {} | {} FPS {} | {} | Trim F{}..F{}",
        doc.current_frame + 1,
        doc.frames.len(),
        format_zoom_x(eff),
        doc.fps,
        doc.speed.label(),
        if doc.playing { "Playing" } else { "Paused" },
        doc.trim_in + 1,
        doc.trim_out + 1,
    );
    tree.app_control(
        layout::app_control_rect(),
        "ScreenCraft Control",
        &ctl_summary,
    );

    // 1. Top Toolbar (16 interactive controls)
    tree.button(
        NID_IMPORT_PNG,
        layout::import_png_rect(),
        "Import PNG Frame",
        true,
        false,
    );
    tree.button(
        NID_CAPTURE_FRAME,
        layout::capture_btn_rect(),
        "Capture Snapshot Frame",
        true,
        false,
    );
    tree.button(
        NID_SAVE_PROJECT,
        layout::save_btn_rect(),
        "Save Project (.scraft.json)",
        true,
        false,
    );
    tree.button(
        NID_LOAD_PROJECT,
        layout::load_btn_rect(),
        "Load Project (.scraft.json)",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_GIF,
        layout::export_gif_rect(),
        "Export Animated GIF89a",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PNG,
        layout::export_png_rect(),
        "Export Current Frame PNG",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_STRIP,
        layout::export_strip_rect(),
        "Export PNG Filmstrip",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MP4,
        layout::export_mp4_rect(),
        "Export FFmpeg MP4 Script",
        true,
        false,
    );
    tree.button(
        NID_UNDO,
        layout::undo_rect(),
        "Undo (Ctrl+Z)",
        doc.can_undo(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_rect(),
        "Redo (Ctrl+Y)",
        doc.can_redo(),
        false,
    );
    tree.button(
        NID_RELOAD_DEMO,
        layout::demo_rect(),
        "Reload 10-Frame Showcase",
        true,
        false,
    );

    for (i, &fps) in FPS_OPTIONS.iter().enumerate() {
        let lbl = format!("Set {fps} FPS");
        tree.button(
            NID_FPS_BASE + i as u32,
            layout::fps_rect(i),
            &lbl,
            true,
            doc.fps == fps,
        );
    }
    tree.checkbox(
        NID_LOOP,
        layout::loop_rect(),
        "Loop Playback",
        doc.loop_playback,
        true,
    );
    let play_lbl = if doc.playing {
        "Pause Preview (Space)"
    } else {
        "Play Preview (Space)"
    };
    let mut play_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if doc.playing {
        play_st |= ST_SELECTED;
    }
    tree.push(
        NID_PLAY_PAUSE,
        Role::Button,
        play_st,
        layout::play_rect(),
        play_lbl,
        if doc.playing { "Playing" } else { "Paused" },
    );

    // 2. Left Presentation Style Panel (16 interactive controls)
    for (i, wp) in Wallpaper::ALL.iter().copied().enumerate() {
        let lbl = format!("Wallpaper: {}", wp.name());
        tree.button(
            NID_WALLPAPER_BASE + i as u32,
            layout::wallpaper_rect(i),
            &lbl,
            true,
            doc.style.wallpaper == wp,
        );
    }
    for (i, &pad) in PADDING_OPTIONS.iter().enumerate() {
        let lbl = format!("Padding {pad}px");
        tree.button(
            NID_PADDING_BASE + i as u32,
            layout::padding_rect(i),
            &lbl,
            true,
            doc.style.padding == pad,
        );
    }
    for (i, &rad) in RADIUS_OPTIONS.iter().enumerate() {
        let lbl = format!("Corner Radius {rad}px");
        tree.button(
            NID_RADIUS_BASE + i as u32,
            layout::radius_rect(i),
            &lbl,
            true,
            doc.style.corner_radius == rad,
        );
    }
    tree.checkbox(
        NID_DROP_SHADOW,
        layout::drop_shadow_rect(),
        "Drop Shadow",
        doc.style.drop_shadow,
        true,
    );
    tree.checkbox(
        NID_TITLE_CHROME,
        layout::title_chrome_rect(),
        "Window Title Chrome",
        doc.style.title_chrome,
        true,
    );
    tree.textbox(
        NID_PROJECT_PATH,
        layout::project_path_rect(),
        "Project Path (.scraft.json)",
        &doc.project_path,
        doc.focus == FocusField::ProjectPath,
    );

    // 3. Right Cursor, Zoom & Keystroke HUD Inspector (19 interactive controls)
    let cur = doc.active_frame();
    for (i, &z) in ZOOM_PRESETS.iter().enumerate() {
        let lbl = format!("Zoom Keyframe {z}% ({})", format_zoom_x(z));
        tree.button(
            NID_ZOOM_BASE + i as u32,
            layout::zoom_preset_rect(i),
            &lbl,
            true,
            cur.zoom_kf == Some(z),
        );
    }
    tree.button(
        NID_ZOOM_AUTO,
        layout::zoom_auto_rect(),
        "Auto Ease Zoom Interpolation",
        true,
        cur.zoom_kf.is_none(),
    );
    tree.checkbox(
        NID_CLICK_RIPPLE,
        layout::click_ripple_rect(),
        "Click-Ripple Halo",
        cur.click_ripple,
        true,
    );
    tree.button(
        NID_CENTER_CURSOR,
        layout::center_cursor_rect(),
        "Center Cursor Focus",
        true,
        false,
    );

    for (i, &preset) in HUD_PRESETS.iter().enumerate() {
        let lbl = if preset.is_empty() {
            String::from("Keystroke HUD: Off")
        } else {
            format!("Keystroke HUD: {preset}")
        };
        tree.button(
            NID_HUD_PRESET_BASE + i as u32,
            layout::hud_preset_rect(i),
            &lbl,
            true,
            cur.key_hud == preset,
        );
    }
    tree.textbox(
        NID_HUD_INPUT,
        layout::hud_input_rect(),
        "Custom Keystroke HUD Label",
        &cur.key_hud,
        doc.focus == FocusField::HudInput,
    );

    tree.button(
        NID_TRIM_IN,
        layout::trim_in_rect(),
        "Set Trim In Marker",
        true,
        false,
    );
    tree.button(
        NID_TRIM_OUT,
        layout::trim_out_rect(),
        "Set Trim Out Marker",
        true,
        false,
    );
    tree.button(
        NID_TRIM_FULL,
        layout::trim_full_rect(),
        "Reset Full Trim Range",
        true,
        false,
    );

    for (i, sp) in SpeedMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Speed {}", sp.label());
        tree.button(
            NID_SPEED_BASE + i as u32,
            layout::speed_rect(i),
            &lbl,
            true,
            doc.speed == sp,
        );
    }
    tree.textbox(
        NID_IMPORT_PATH,
        layout::import_path_rect(),
        "PNG Import Path",
        &doc.import_path,
        doc.focus == FocusField::ImportPath,
    );

    // 4. Bottom Frame Strip Timeline (8 action buttons + ScrollArea + up to 10 frame cards)
    tree.button(
        NID_FIRST_FRAME,
        layout::first_frame_rect(),
        "First Frame",
        doc.current_frame > 0,
        false,
    );
    tree.button(
        NID_PREV_FRAME,
        layout::prev_frame_rect(),
        "Previous Frame",
        doc.frames.len() > 1,
        false,
    );
    tree.button(
        NID_NEXT_FRAME,
        layout::next_frame_rect(),
        "Next Frame",
        doc.frames.len() > 1,
        false,
    );
    tree.button(
        NID_LAST_FRAME,
        layout::last_frame_rect(),
        "Last Frame",
        doc.current_frame + 1 < doc.frames.len(),
        false,
    );
    tree.button(
        NID_DUP_FRAME,
        layout::dup_frame_rect(),
        "Duplicate Frame",
        true,
        false,
    );
    tree.button(
        NID_DEL_FRAME,
        layout::del_frame_rect(),
        "Delete Frame",
        doc.frames.len() > 1,
        false,
    );
    tree.button(
        NID_MOVE_LEFT,
        layout::move_left_rect(),
        "Move Frame Left",
        doc.current_frame > 0,
        false,
    );
    tree.button(
        NID_MOVE_RIGHT,
        layout::move_right_rect(),
        "Move Frame Right",
        doc.current_frame + 1 < doc.frames.len(),
        false,
    );

    let vis_cards = doc.visible_timeline_count();
    let strip_val = format!(
        "F{}/{} (showing {}-{})",
        doc.current_frame + 1,
        doc.frames.len(),
        doc.timeline_scroll + 1,
        doc.timeline_scroll + vis_cards,
    );
    tree.scrollarea(
        NID_TIMELINE_STRIP,
        layout::timeline_strip_rect(),
        "Timeline Frame Strip",
        &strip_val,
    );

    for slot in 0..vis_cards {
        let fi = doc.timeline_scroll + slot;
        let fr = &doc.frames[fi];
        let eff_i = effective_zoom_pct(&doc.frames, fi);
        let lbl = format!("Frame {}: {}", fi + 1, fr.label);
        let in_trim = fi >= doc.trim_in && fi <= doc.trim_out;
        let val = format!(
            "{}{}{}{}",
            format_zoom_x(eff_i),
            if fr.zoom_kf.is_some() { "K" } else { "A" },
            if fr.click_ripple { " Ripple" } else { "" },
            if !in_trim { " [Trimmed]" } else { "" },
        );
        tree.list_item_in(
            NID_FRAME_CARD_BASE + slot as u32,
            NID_TIMELINE_STRIP,
            layout::frame_card_rect(slot),
            &lbl,
            &val,
            doc.current_frame == fi,
        );
    }

    // 5. Center Preview Stage Canvas & Status Bar
    let stage_val = format!(
        "F{}/{} {} {} | Cursor({},{}) | Ripple:{} | HUD:{} | WP:{} | Trim:F{}..F{}",
        doc.current_frame + 1,
        doc.frames.len(),
        format_zoom_x(eff),
        if cur.zoom_kf.is_some() { "Key" } else { "Auto" },
        cur.cursor_x,
        cur.cursor_y,
        if cur.click_ripple { "ON" } else { "OFF" },
        if cur.key_hud.is_empty() { "-" } else { &cur.key_hud },
        doc.style.wallpaper.short_label(),
        doc.trim_in + 1,
        doc.trim_out + 1,
    );
    let mut stage_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE
        | CAP_ADJUST
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        stage_st |= ST_FOCUSED;
    }
    tree.push(
        NID_STAGE,
        Role::Canvas,
        stage_st,
        STAGE_IMG_RECT,
        "ScreenCraft Preview Stage",
        &stage_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

// ---------------------------------------------------------------------------
// Parsing & Command Helpers (zero float arithmetic)
// ---------------------------------------------------------------------------

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_wallpaper_name(s: &str) -> Option<Wallpaper> {
    let t = s.trim();
    if verb_eq(t, "midnight") || verb_eq(t, "midnight_mesh") || t == "0" {
        Some(Wallpaper::MidnightMesh)
    } else if verb_eq(t, "sunset") || verb_eq(t, "sunset_coral") || t == "1" {
        Some(Wallpaper::SunsetCoral)
    } else if verb_eq(t, "emerald") || verb_eq(t, "emerald_glass") || t == "2" {
        Some(Wallpaper::EmeraldGlass)
    } else if verb_eq(t, "slate") || verb_eq(t, "slate_minimal") || t == "3" {
        Some(Wallpaper::SlateMinimal)
    } else if verb_eq(t, "indigo") || verb_eq(t, "cyber_indigo") || t == "4" {
        Some(Wallpaper::CyberIndigo)
    } else if verb_eq(t, "none") || verb_eq(t, "transparent") || t == "5" {
        Some(Wallpaper::None)
    } else {
        None
    }
}

fn parse_speed_name(s: &str) -> Option<SpeedMode> {
    let t = s.trim();
    if verb_eq(t, "0.5x") || verb_eq(t, "half") || t == "0" {
        Some(SpeedMode::Half)
    } else if verb_eq(t, "1x") || verb_eq(t, "normal") || t == "1" {
        Some(SpeedMode::Normal)
    } else if verb_eq(t, "2x") || verb_eq(t, "double") || t == "2" {
        Some(SpeedMode::Double)
    } else {
        None
    }
}

fn handle_zoom_arg(doc: &mut ScreenCraftDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "auto") || verb_eq(s, "ease") || verb_eq(s, "reset") {
        doc.set_zoom_kf(None);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur = doc.current_effective_zoom() as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 20, 100, 220) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_zoom_kf(Some(next as u16));
    SemanticOutcome::Ok
}

fn handle_timeline_scroll(doc: &mut ScreenCraftDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || doc.frames.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "left") || verb_eq(s, "prev") || verb_eq(s, "up") {
        doc.prev_frame();
        SemanticOutcome::Ok
    } else if verb_eq(s, "right") || verb_eq(s, "next") || verb_eq(s, "down") {
        doc.next_frame();
        SemanticOutcome::Ok
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") || verb_eq(s, "page_left") {
        let next = doc.current_frame.saturating_sub(3);
        doc.select_frame(next);
        SemanticOutcome::Ok
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") || verb_eq(s, "page_right") {
        let next = (doc.current_frame + 3).min(doc.frames.len() - 1);
        doc.select_frame(next);
        SemanticOutcome::Ok
    } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "first") {
        doc.first_frame();
        SemanticOutcome::Ok
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "last") {
        doc.last_frame();
        SemanticOutcome::Ok
    } else if let Some(next) = parse_adjust_delta(
        s,
        doc.current_frame as i32,
        1,
        0,
        (doc.frames.len() - 1) as i32,
    ) {
        doc.select_frame(next as usize);
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Execute a Semantic Control v3 command string against `ScreenCraftDoc` and `FsBackend`.
pub fn execute_command(
    doc: &mut ScreenCraftDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> (SemanticOutcome, Option<SemanticIoLog>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }

    if verb_eq(verb, "capture") {
        if doc.capture_new_frame() {
            if let Some(lbl) = parse_kv_arg(args, "label") {
                doc.set_frame_label(lbl);
            }
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "import_png") {
        if let Some(p) = parse_kv_arg(args, "path") {
            doc.import_path = String::from(p);
        } else {
            let trimmed = unquote_if_wrapped(args);
            if !trimmed.is_empty() {
                doc.import_path = String::from(trimmed);
            }
        }
        return match doc.import_png_frame(fs) {
            Ok(used) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "png.import",
                    path: used,
                    ok: true,
                    detail: format!("frame {}", doc.current_frame + 1),
                }),
            ),
            Err(e) => {
                doc.status = format!("Import failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "png.import",
                        path: doc.import_path.clone(),
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "frame") {
        let t = args.trim();
        if verb_eq(t, "first") {
            doc.first_frame();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "prev") {
            doc.prev_frame();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "next") {
            doc.next_frame();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "last") {
            doc.last_frame();
            return (SemanticOutcome::Ok, None);
        }
        let Ok(one_based) = t.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if one_based >= 1 && one_based <= doc.frames.len() {
            doc.select_frame(one_based - 1);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "frame.dup") {
        let _ = doc.duplicate_frame();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "frame.del") {
        let _ = doc.delete_frame();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "frame.move") {
        let t = args.trim();
        if verb_eq(t, "left") {
            let _ = doc.move_frame_left();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "right") {
            let _ = doc.move_frame_right();
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "frame.label") {
        let lbl = unquote_if_wrapped(args);
        if lbl.is_empty() {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.set_frame_label(lbl);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "cursor") {
        let t = args.trim();
        if verb_eq(t, "center") {
            doc.center_cursor();
            return (SemanticOutcome::Ok, None);
        }
        if let (Some(xs), Some(ys)) = (parse_kv_arg(t, "x"), parse_kv_arg(t, "y")) {
            let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) else {
                return (SemanticOutcome::Unsupported, None);
            };
            doc.set_cursor_pos(x, y);
            return (SemanticOutcome::Ok, None);
        }
        let mut parts = t.split_whitespace();
        let (Some(xs), Some(ys)) = (parts.next(), parts.next()) else {
            return (SemanticOutcome::Unsupported, None);
        };
        let (Ok(x), Ok(y)) = (xs.parse::<i32>(), ys.parse::<i32>()) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_cursor_pos(x, y);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "zoom") {
        return (handle_zoom_arg(doc, args), None);
    }
    if verb_eq(verb, "ripple") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_click_ripple();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !doc.active_frame().click_ripple {
                doc.toggle_click_ripple();
            }
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if doc.active_frame().click_ripple {
                doc.toggle_click_ripple();
            }
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "hud") {
        let t = unquote_if_wrapped(args);
        if verb_eq(t, "off") || verb_eq(t, "clear") {
            doc.set_key_hud("");
        } else {
            doc.set_key_hud(t);
        }
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "wallpaper") {
        let Some(wp) = parse_wallpaper_name(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_wallpaper(wp);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "padding") {
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim()).trim();
        let Ok(pad) = clean.parse::<u16>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if !PADDING_OPTIONS.contains(&pad) {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.set_padding(pad);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "radius") {
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim()).trim();
        let Ok(rad) = clean.parse::<u16>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if !RADIUS_OPTIONS.contains(&rad) {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.set_corner_radius(rad);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "shadow") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_drop_shadow();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !doc.style.drop_shadow {
                doc.toggle_drop_shadow();
            }
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if doc.style.drop_shadow {
                doc.toggle_drop_shadow();
            }
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "chrome") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_title_chrome();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !doc.style.title_chrome {
                doc.toggle_title_chrome();
            }
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if doc.style.title_chrome {
                doc.toggle_title_chrome();
            }
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "trim") {
        let t = args.trim();
        if verb_eq(t, "full") || verb_eq(t, "reset") {
            doc.reset_trim_full();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "in") {
            doc.set_trim_in_here();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(t, "out") {
            doc.set_trim_out_here();
            return (SemanticOutcome::Ok, None);
        }
        let in_arg = parse_kv_arg(t, "in");
        let out_arg = parse_kv_arg(t, "out");
        if in_arg.is_none() && out_arg.is_none() {
            return (SemanticOutcome::Unsupported, None);
        }
        let start = match in_arg {
            Some(v) => match v.parse::<usize>() {
                Ok(n) if n >= 1 && n <= doc.frames.len() => n - 1,
                _ => return (SemanticOutcome::Unsupported, None),
            },
            None => doc.trim_in,
        };
        let end = match out_arg {
            Some(v) => match v.parse::<usize>() {
                Ok(n) if n >= 1 && n <= doc.frames.len() => n - 1,
                _ => return (SemanticOutcome::Unsupported, None),
            },
            None => doc.trim_out,
        };
        doc.set_trim_range(start, end);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "fps") {
        let Ok(fps) = args.trim().parse::<u16>() else {
            return (SemanticOutcome::Unsupported, None);
        };
        if !FPS_OPTIONS.contains(&fps) {
            return (SemanticOutcome::Unsupported, None);
        }
        doc.set_fps(fps);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "speed") {
        let Some(sp) = parse_speed_name(args) else {
            return (SemanticOutcome::Unsupported, None);
        };
        doc.set_speed(sp);
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "loop") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_loop();
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !doc.loop_playback {
                doc.toggle_loop();
            }
            return (SemanticOutcome::Ok, None);
        }
        if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if doc.loop_playback {
                doc.toggle_loop();
            }
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }
    if verb_eq(verb, "play") {
        if !doc.playing {
            doc.toggle_play();
        }
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "pause") || verb_eq(verb, "stop") {
        if doc.playing {
            doc.toggle_play();
        }
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "reload_demo") {
        doc.reload_showcase();
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "save") {
        if let Some(p) = parse_kv_arg(args, "path") {
            doc.project_path = String::from(p);
        } else {
            let trimmed = unquote_if_wrapped(args);
            if !trimmed.is_empty() {
                doc.project_path = String::from(trimmed);
            }
        }
        let path = if doc.project_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            doc.project_path.clone()
        };
        return match doc.save_project_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "project.save",
                    path,
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "project.save",
                        path,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "load") {
        if let Some(p) = parse_kv_arg(args, "path") {
            doc.project_path = String::from(p);
        } else {
            let trimmed = unquote_if_wrapped(args);
            if !trimmed.is_empty() {
                doc.project_path = String::from(trimmed);
            }
        }
        let path = if doc.project_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            doc.project_path.clone()
        };
        return match doc.load_project_from_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "project.load",
                    path,
                    ok: true,
                    detail: format!("{} frames", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "project.load",
                        path,
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_gif") {
        return match doc.export_gif_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "gif.export",
                    path: String::from(DEFAULT_GIF_PATH),
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("GIF export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "gif.export",
                        path: String::from(DEFAULT_GIF_PATH),
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_png") {
        return match doc.export_frame_png_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "png.export",
                    path: String::from(DEFAULT_FRAME_PNG_PATH),
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("PNG export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "png.export",
                        path: String::from(DEFAULT_FRAME_PNG_PATH),
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_strip") {
        return match doc.export_strip_png_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "strip.export",
                    path: String::from(DEFAULT_STRIP_PNG_PATH),
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("Strip export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "strip.export",
                        path: String::from(DEFAULT_STRIP_PNG_PATH),
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "export_mp4") {
        return match doc.export_mp4_script_to_fs(fs) {
            Ok(n) => (
                SemanticOutcome::Ok,
                Some(SemanticIoLog {
                    verb: "mp4.export",
                    path: String::from(DEFAULT_MP4_SCRIPT_PATH),
                    ok: true,
                    detail: format!("{}B", n),
                }),
            ),
            Err(e) => {
                doc.status = format!("MP4 script export failed: {e}");
                (
                    SemanticOutcome::Ok,
                    Some(SemanticIoLog {
                        verb: "mp4.export",
                        path: String::from(DEFAULT_MP4_SCRIPT_PATH),
                        ok: false,
                        detail: e,
                    }),
                )
            }
        };
    }
    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: capture, import_png, frame, cursor, zoom, ripple, hud, wallpaper, padding, radius, trim, fps, speed, play, pause, save, load, export_*, schema, status",
        );
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {}B JSON", COMMANDS.len(), json.len());
        return (SemanticOutcome::Ok, None);
    }
    if verb_eq(verb, "status") {
        let eff = doc.current_effective_zoom();
        doc.status = format!(
            "{} | F{}/{} {} | {} FPS {} | WP:{} | Trim F{}..F{}",
            doc.title,
            doc.current_frame + 1,
            doc.frames.len(),
            format_zoom_x(eff),
            doc.fps,
            doc.speed.label(),
            doc.style.wallpaper.short_label(),
            doc.trim_in + 1,
            doc.trim_out + 1,
        );
        return (SemanticOutcome::Ok, None);
    }

    (SemanticOutcome::Unsupported, None)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` with optional file I/O telemetry for `SemanticLogger`.
pub fn handle_semantic_act_with_io(
    doc: &mut ScreenCraftDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<SemanticIoLog>) {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_IMPORT_PNG if is_click => execute_command(doc, fs, "import_png"),
        NID_CAPTURE_FRAME if is_click => {
            doc.capture_new_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_SAVE_PROJECT if is_click => execute_command(doc, fs, "save"),
        NID_LOAD_PROJECT if is_click => execute_command(doc, fs, "load"),
        NID_EXPORT_GIF if is_click => execute_command(doc, fs, "export_gif"),
        NID_EXPORT_PNG if is_click => execute_command(doc, fs, "export_png"),
        NID_EXPORT_STRIP if is_click => execute_command(doc, fs, "export_strip"),
        NID_EXPORT_MP4 if is_click => execute_command(doc, fs, "export_mp4"),
        NID_UNDO if is_click => {
            doc.undo();
            (SemanticOutcome::Ok, None)
        }
        NID_REDO if is_click => {
            doc.redo();
            (SemanticOutcome::Ok, None)
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            (SemanticOutcome::Ok, None)
        }
        id if (NID_FPS_BASE..NID_FPS_BASE + FPS_OPTIONS.len() as u32).contains(&id) => {
            let idx = (id - NID_FPS_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_fps(FPS_OPTIONS[idx]);
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Adjust(arg) => {
                    let cur = FPS_OPTIONS
                        .iter()
                        .position(|&f| f == doc.fps)
                        .unwrap_or(1) as i32;
                    let Some(next) = parse_adjust_delta(arg, cur, 1, 0, (FPS_OPTIONS.len() - 1) as i32)
                    else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    doc.set_fps(FPS_OPTIONS[next as usize]);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
            (SemanticOutcome::Ok, None)
        }
        NID_PLAY_PAUSE if is_click || matches!(action, SemanticAction::Toggle) => {
            doc.toggle_play();
            (SemanticOutcome::Ok, None)
        }
        id if (NID_WALLPAPER_BASE..NID_WALLPAPER_BASE + Wallpaper::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_WALLPAPER_BASE) as usize;
            doc.set_wallpaper(Wallpaper::from_index(idx));
            (SemanticOutcome::Ok, None)
        }
        id if (NID_PADDING_BASE..NID_PADDING_BASE + PADDING_OPTIONS.len() as u32).contains(&id) => {
            let idx = (id - NID_PADDING_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_padding(PADDING_OPTIONS[idx]);
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Adjust(arg) => {
                    let cur = PADDING_OPTIONS
                        .iter()
                        .position(|&p| p == doc.style.padding)
                        .unwrap_or(2) as i32;
                    let Some(next) =
                        parse_adjust_delta(arg, cur, 1, 0, (PADDING_OPTIONS.len() - 1) as i32)
                    else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    doc.set_padding(PADDING_OPTIONS[next as usize]);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        id if (NID_RADIUS_BASE..NID_RADIUS_BASE + RADIUS_OPTIONS.len() as u32).contains(&id) => {
            let idx = (id - NID_RADIUS_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_corner_radius(RADIUS_OPTIONS[idx]);
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Adjust(arg) => {
                    let cur = RADIUS_OPTIONS
                        .iter()
                        .position(|&r| r == doc.style.corner_radius)
                        .unwrap_or(2) as i32;
                    let Some(next) =
                        parse_adjust_delta(arg, cur, 1, 0, (RADIUS_OPTIONS.len() - 1) as i32)
                    else {
                        return (SemanticOutcome::Unsupported, None);
                    };
                    doc.set_corner_radius(RADIUS_OPTIONS[next as usize]);
                    (SemanticOutcome::Ok, None)
                }
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        NID_DROP_SHADOW if is_toggle => {
            doc.toggle_drop_shadow();
            (SemanticOutcome::Ok, None)
        }
        NID_TITLE_CHROME if is_toggle => {
            doc.toggle_title_chrome();
            (SemanticOutcome::Ok, None)
        }
        NID_PROJECT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ProjectPath;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                doc.project_path = String::from(v.trim());
                doc.focus = FocusField::ProjectPath;
                doc.status = format!("Project path set: {}", doc.project_path);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (NID_ZOOM_BASE..NID_ZOOM_BASE + ZOOM_PRESETS.len() as u32).contains(&id) => {
            let idx = (id - NID_ZOOM_BASE) as usize;
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_zoom_kf(Some(ZOOM_PRESETS[idx]));
                    (SemanticOutcome::Ok, None)
                }
                SemanticAction::Adjust(arg) => (handle_zoom_arg(doc, arg), None),
                _ => (SemanticOutcome::Unsupported, None),
            }
        }
        NID_ZOOM_AUTO => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_zoom_kf(None);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(doc, arg), None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_CLICK_RIPPLE if is_toggle => {
            doc.toggle_click_ripple();
            (SemanticOutcome::Ok, None)
        }
        NID_CENTER_CURSOR if is_click => {
            doc.center_cursor();
            (SemanticOutcome::Ok, None)
        }
        id if (NID_HUD_PRESET_BASE..NID_HUD_PRESET_BASE + HUD_PRESETS.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_HUD_PRESET_BASE) as usize;
            doc.set_key_hud(HUD_PRESETS[idx]);
            (SemanticOutcome::Ok, None)
        }
        NID_HUD_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::HudInput;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                doc.set_key_hud(v);
                doc.focus = FocusField::HudInput;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_TRIM_IN if is_click => {
            doc.set_trim_in_here();
            (SemanticOutcome::Ok, None)
        }
        NID_TRIM_OUT if is_click => {
            doc.set_trim_out_here();
            (SemanticOutcome::Ok, None)
        }
        NID_TRIM_FULL if is_click => {
            doc.reset_trim_full();
            (SemanticOutcome::Ok, None)
        }
        id if (NID_SPEED_BASE..NID_SPEED_BASE + SpeedMode::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_SPEED_BASE) as usize;
            doc.set_speed(SpeedMode::from_index(idx));
            (SemanticOutcome::Ok, None)
        }
        NID_IMPORT_PATH => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::ImportPath;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::SetValue(v) => {
                doc.import_path = String::from(v.trim());
                doc.focus = FocusField::ImportPath;
                doc.status = format!("Import path set: {}", doc.import_path);
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_FIRST_FRAME if is_click => {
            doc.first_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_PREV_FRAME if is_click => {
            doc.prev_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_NEXT_FRAME if is_click => {
            doc.next_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_LAST_FRAME if is_click => {
            doc.last_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_DUP_FRAME if is_click => {
            doc.duplicate_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_DEL_FRAME if is_click => {
            doc.delete_frame();
            (SemanticOutcome::Ok, None)
        }
        NID_MOVE_LEFT if is_click => {
            doc.move_frame_left();
            (SemanticOutcome::Ok, None)
        }
        NID_MOVE_RIGHT if is_click => {
            doc.move_frame_right();
            (SemanticOutcome::Ok, None)
        }
        NID_TIMELINE_STRIP => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                (handle_timeline_scroll(doc, arg), None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        id if (NID_FRAME_CARD_BASE..NID_FRAME_CARD_BASE + 10).contains(&id) && is_click => {
            let slot = (id - NID_FRAME_CARD_BASE) as usize;
            let fidx = doc.timeline_scroll + slot;
            if fidx < doc.frames.len() {
                doc.select_frame(fidx);
                (SemanticOutcome::Ok, None)
            } else {
                (SemanticOutcome::NotFound, None)
            }
        }
        NID_STAGE => match action {
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::None;
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Scroll(arg) => (handle_timeline_scroll(doc, arg), None),
            SemanticAction::Adjust(arg) => (handle_zoom_arg(doc, arg), None),
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Toggle => (SemanticOutcome::Unsupported, None),
        },
        NID_STATUS => (SemanticOutcome::Unsupported, None),
        _ => (SemanticOutcome::NotFound, None),
    }
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ScreenCraftDoc` and `FsBackend`.
#[cfg_attr(target_os = "none", allow(dead_code))]
pub fn handle_semantic_act(
    doc: &mut ScreenCraftDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_io(doc, fs, node_id, action).0
}
