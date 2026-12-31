//! SubCraft — OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command dispatcher,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` router.
//!
//! Exposes `NID_APP_CTL` (`id=1`), `Role::ScrollArea` (`NID_CUE_LIST` with `parent_id` rows),
//! `Role::Canvas` (`NID_STAGE_PREVIEW`), `Role::Slider` (`NID_ZOOM_SLIDER`, `NID_TIMELINE`),
//! explicit `CAP_*` bits, and full zero-coordinate command control (`<= 96` nodes).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST,
    CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{SubDocument, MAX_TIMELINE_ZOOM, MAX_VISIBLE_CUE_ROWS, MIN_TIMELINE_ZOOM};
use crate::layout::{self, STAGE_VIEWPORT_RECT, STATUS_RECT};
use crate::model::{
    format_short_time, format_srt_time, format_tenths, parse_timestamp_ms, AlignMode, AspectMode,
    FocusField, StylePreset,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` is reserved!)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_SRT: u32 = 13;
pub const NID_EXPORT_ASS: u32 = 14;
pub const NID_EXPORT_VTT: u32 = 15;
pub const NID_EXPORT_FFMPEG: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_SHIFT_MINUS: u32 = 19;
pub const NID_SHIFT_PLUS: u32 = 20;
pub const NID_ASPECT_16_9: u32 = 21;
pub const NID_ASPECT_9_16: u32 = 22;
pub const NID_TOGGLE_BOX: u32 = 23;
pub const NID_TOGGLE_KARAOKE: u32 = 24;
pub const NID_PLAY_PAUSE: u32 = 25;

pub const NID_CUE_LIST: u32 = 29;
pub const NID_SEARCH_INPUT: u32 = 30;
pub const NID_CLEAR_SEARCH: u32 = 31;
pub const NID_RELOAD_DEMO: u32 = 32;
pub const NID_ADD_CUE: u32 = 33;
pub const NID_DUP_CUE: u32 = 34;
pub const NID_DEL_CUE: u32 = 35;
pub const NID_SPLIT_CUE: u32 = 36;
pub const NID_MERGE_CUE: u32 = 37;
pub const NID_SCROLL_UP: u32 = 38;
pub const NID_SCROLL_DOWN: u32 = 39;
pub const NID_CUE_ROW_BASE: u32 = 40; // 40..=47 (up to 8 visible rows, parent = NID_CUE_LIST)

pub const NID_ALIGN_BASE: u32 = 50; // 50=Top, 51=Center, 52=Bottom
pub const NID_STAGE_PREVIEW: u32 = 54;
pub const NID_PRESET_BASE: u32 = 55; // 55..=58 (4 style presets)
pub const NID_START_MINUS: u32 = 60;
pub const NID_START_PLUS: u32 = 61;
pub const NID_END_MINUS: u32 = 62;
pub const NID_END_PLUS: u32 = 63;
pub const NID_CPS_BADGE: u32 = 64;
pub const NID_CUE_TEXT_INPUT: u32 = 65;
pub const NID_PATH_INPUT: u32 = 66;

pub const NID_SEEK_START: u32 = 70;
pub const NID_PREV_CUE: u32 = 71;
pub const NID_NEXT_CUE: u32 = 72;
pub const NID_SEEK_END: u32 = 73;
pub const NID_ZOOM_OUT: u32 = 74;
pub const NID_ZOOM_IN: u32 = 75;
pub const NID_TIMELINE: u32 = 76;
pub const NID_ZOOM_SLIDER: u32 = 77;

pub const NID_STATUS: u32 = 90;

/// Complete declarative Semantic Control v3 command surface for SubCraft (`NID_APP_CTL = 1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "project.new",
        args: "",
        summary: "Create new blank subtitle project",
    },
    CommandSpec {
        verb: "project.demo",
        args: "",
        summary: "Reload 10-cue bilingual showcase",
    },
    CommandSpec {
        verb: "project.save",
        args: "[path]",
        summary: "Save project (.sub.json/.srt/.ass/.vtt)",
    },
    CommandSpec {
        verb: "project.load",
        args: "[path]",
        summary: "Load project or subtitle file",
    },
    CommandSpec {
        verb: "project.path",
        args: "<path>",
        summary: "Set active project file path",
    },
    CommandSpec {
        verb: "export.srt",
        args: "",
        summary: "Export SubRip (.srt)",
    },
    CommandSpec {
        verb: "export.ass",
        args: "",
        summary: "Export Advanced SubStation Alpha (.ass)",
    },
    CommandSpec {
        verb: "export.vtt",
        args: "",
        summary: "Export WebVTT (.vtt)",
    },
    CommandSpec {
        verb: "export.ffmpeg",
        args: "",
        summary: "Export FFmpeg burn-in script (+ASS/SRT)",
    },
    CommandSpec {
        verb: "cue.select",
        args: "<1..N|prev|next>",
        summary: "Select cue by 1-based number or prev/next",
    },
    CommandSpec {
        verb: "cue.add",
        args: "",
        summary: "Insert new subtitle cue after active cue",
    },
    CommandSpec {
        verb: "cue.duplicate",
        args: "",
        summary: "Duplicate active subtitle cue",
    },
    CommandSpec {
        verb: "cue.delete",
        args: "",
        summary: "Delete active subtitle cue",
    },
    CommandSpec {
        verb: "cue.split",
        args: "",
        summary: "Split active cue at midpoint",
    },
    CommandSpec {
        verb: "cue.merge",
        args: "",
        summary: "Merge active cue with next cue",
    },
    CommandSpec {
        verb: "cue.text",
        args: "<text>",
        summary: "Set active cue text (use \\n for newline)",
    },
    CommandSpec {
        verb: "cue.speaker",
        args: "<name>",
        summary: "Set active cue speaker label",
    },
    CommandSpec {
        verb: "cue.nudge_start",
        args: "<+N|-N>",
        summary: "Nudge active cue start ms (default +100)",
    },
    CommandSpec {
        verb: "cue.nudge_end",
        args: "<+N|-N>",
        summary: "Nudge active cue end ms (default +100)",
    },
    CommandSpec {
        verb: "cue.shift",
        args: "<+N|-N>",
        summary: "Shift all cues by delta ms (default +500)",
    },
    CommandSpec {
        verb: "search",
        args: "[query|clear]",
        summary: "Filter cue list or clear search filter",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll cue list viewport",
    },
    CommandSpec {
        verb: "stage.aspect",
        args: "<16:9|9:16|toggle>",
        summary: "Set stage aspect ratio",
    },
    CommandSpec {
        verb: "stage.preset",
        args: "<0..3|shorts|netflix|cinema|karaoke>",
        summary: "Select subtitle style preset",
    },
    CommandSpec {
        verb: "stage.align",
        args: "<top|center|bottom>",
        summary: "Set vertical caption alignment",
    },
    CommandSpec {
        verb: "stage.box",
        args: "<on|off|toggle>",
        summary: "Toggle subtitle backdrop box",
    },
    CommandSpec {
        verb: "stage.karaoke",
        args: "<on|off|toggle>",
        summary: "Toggle active-word karaoke highlight",
    },
    CommandSpec {
        verb: "play",
        args: "[toggle|on|off]",
        summary: "Play or pause preview timeline",
    },
    CommandSpec {
        verb: "seek",
        args: "<ms|time|start|end|+N|-N>",
        summary: "Seek playhead to ms, timestamp, or delta",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+1|-1|=1..4|in|out|min|max>",
        summary: "Adjust timeline zoom (1x..4x)",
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
        verb: "help",
        args: "",
        summary: "Show SubCraft command summary",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Show live cue, playhead, and log status",
    },
];

fn push_select_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

fn push_toggle_button(
    tree: &mut SemanticTree,
    id: u32,
    rect: gui_core::Rect,
    label: &str,
    enabled: bool,
    selected: bool,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    tree.push(id, Role::Button, st, rect, label, "");
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for SubCraft.
pub fn schema_json(doc: &SubDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("subcraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`<= 96` nodes) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &SubDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    let ctl_summary = format!(
        "cue={}/{} @{} {} {} {}",
        doc.selected_cue + 1,
        doc.cues.len(),
        format_short_time(doc.playhead_ms),
        doc.aspect.label(),
        doc.preset.spec().short_name,
        if doc.playing { "PLAY" } else { "PAUSED" }
    );
    tree.app_control(layout::app_control_rect(), "SubCraft Control", &ctl_summary);

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Subtitle Project", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.sub.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Subtitle/Project File", true, false);
    tree.button(NID_EXPORT_SRT, layout::export_srt_rect(), "Export SubRip (.srt)", true, false);
    tree.button(
        NID_EXPORT_ASS,
        layout::export_ass_rect(),
        "Export Advanced SubStation Alpha (.ass)",
        true,
        false,
    );
    tree.button(NID_EXPORT_VTT, layout::export_vtt_rect(), "Export WebVTT (.vtt)", true, false);
    tree.button(
        NID_EXPORT_FFMPEG,
        layout::export_ffmpeg_rect(),
        "Export FFmpeg Burn-in Script",
        true,
        false,
    );
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(
        NID_SHIFT_MINUS,
        layout::shift_minus_rect(),
        "Shift All Cues -500ms",
        !doc.cues.is_empty(),
        false,
    );
    tree.button(
        NID_SHIFT_PLUS,
        layout::shift_plus_rect(),
        "Shift All Cues +500ms",
        !doc.cues.is_empty(),
        false,
    );
    push_select_button(
        &mut tree,
        NID_ASPECT_16_9,
        layout::aspect_16_9_rect(),
        "Stage Aspect 16:9 Widescreen",
        true,
        doc.aspect == AspectMode::Wide16x9,
    );
    push_select_button(
        &mut tree,
        NID_ASPECT_9_16,
        layout::aspect_9_16_rect(),
        "Stage Aspect 9:16 Shorts",
        true,
        doc.aspect == AspectMode::Shorts9x16,
    );
    tree.checkbox(
        NID_TOGGLE_BOX,
        layout::toggle_box_rect(),
        "Subtitle Backdrop Box",
        doc.show_box,
        true,
    );
    tree.checkbox(
        NID_TOGGLE_KARAOKE,
        layout::toggle_karaoke_rect(),
        "Karaoke Active-Word Highlight",
        doc.karaoke_active,
        true,
    );
    let play_lbl = if doc.playing {
        "Pause Preview (Space)"
    } else {
        "Play Preview (Space)"
    };
    push_toggle_button(&mut tree, NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Cue List & Search Panel
    tree.textbox(
        NID_SEARCH_INPUT,
        layout::search_input_rect(),
        "Search Cues",
        &doc.search_query,
        doc.focus == FocusField::Search,
    );
    tree.button(
        NID_CLEAR_SEARCH,
        layout::clear_search_rect(),
        "Clear Search Filter",
        !doc.search_query.is_empty(),
        false,
    );
    tree.button(
        NID_RELOAD_DEMO,
        layout::reload_demo_rect(),
        "Reload Bilingual Showcase",
        true,
        false,
    );

    tree.button(NID_ADD_CUE, layout::add_cue_rect(), "Add New Cue", true, false);
    tree.button(
        NID_DUP_CUE,
        layout::dup_cue_rect(),
        "Duplicate Cue",
        doc.active_cue().is_some(),
        false,
    );
    tree.button(
        NID_DEL_CUE,
        layout::del_cue_rect(),
        "Delete Cue",
        doc.cues.len() > 1,
        false,
    );
    let can_split = doc.active_cue().map(|c| c.duration_ms() >= 400).unwrap_or(false);
    tree.button(
        NID_SPLIT_CUE,
        layout::split_cue_rect(),
        "Split Cue at Midpoint",
        can_split,
        false,
    );
    tree.button(
        NID_MERGE_CUE,
        layout::merge_cue_rect(),
        "Merge Cue with Next",
        doc.selected_cue + 1 < doc.cues.len(),
        false,
    );

    let filtered = doc.filtered_indices();
    let max_scroll = filtered.len().saturating_sub(MAX_VISIBLE_CUE_ROWS);
    tree.button(
        NID_SCROLL_UP,
        layout::scroll_up_rect(),
        "Scroll Cue List Up",
        doc.list_scroll > 0,
        false,
    );
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Cue List Down",
        doc.list_scroll < max_scroll,
        false,
    );

    let visible = doc.visible_filtered_slice();
    let list_val = if filtered.is_empty() {
        String::from("0 matching cues")
    } else {
        format!(
            "rows {}-{} of {} (sel #{})",
            doc.list_scroll + 1,
            doc.list_scroll + visible.len(),
            filtered.len(),
            doc.selected_cue + 1
        )
    };
    tree.scrollarea(NID_CUE_LIST, layout::cue_list_rect(), "Subtitle Cue List", &list_val);

    for (vis_row, &cue_idx) in visible.iter().enumerate() {
        let cue = &doc.cues[cue_idx];
        let lbl = format!(
            "Cue #{} ({}-{})",
            cue_idx + 1,
            format_short_time(cue.start_ms),
            format_short_time(cue.end_ms)
        );
        let val = format!(
            "{} [{} CPS]",
            cue.single_line_preview(),
            format_tenths(cue.cps_tenths())
        );
        tree.list_item_in(
            NID_CUE_ROW_BASE + vis_row as u32,
            NID_CUE_LIST,
            layout::cue_row_rect(vis_row),
            &lbl,
            &val,
            cue_idx == doc.selected_cue,
        );
    }

    // 3. Right Stage Preview (`Role::Canvas`) & Cue Inspector
    for (i, align) in AlignMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Caption Alignment: {}", align.label());
        push_select_button(
            &mut tree,
            NID_ALIGN_BASE + i as u32,
            layout::align_btn_rect(i),
            &lbl,
            true,
            doc.align == align,
        );
    }

    let stage_val = format!(
        "{} | {} | {} | @{} | Cue #{}/{}",
        doc.aspect.label(),
        doc.preset.spec().name,
        doc.align.label(),
        format_srt_time(doc.playhead_ms),
        doc.selected_cue + 1,
        doc.cues.len()
    );
    let mut stage_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_INVOKE
        | CAP_SET_VALUE
        | CAP_ADJUST;
    if doc.focus == FocusField::None {
        stage_st |= ST_FOCUSED;
    }
    tree.push(
        NID_STAGE_PREVIEW,
        Role::Canvas,
        stage_st,
        STAGE_VIEWPORT_RECT,
        "Live Stage Preview Monitor",
        &stage_val,
    );

    for (i, preset) in StylePreset::ALL.iter().copied().enumerate() {
        let lbl = format!("Style Preset: {}", preset.spec().name);
        push_select_button(
            &mut tree,
            NID_PRESET_BASE + i as u32,
            layout::preset_btn_rect(i),
            &lbl,
            true,
            doc.preset == preset,
        );
    }

    tree.button(
        NID_START_MINUS,
        layout::start_minus_rect(),
        "Nudge Cue Start -100ms",
        doc.active_cue().is_some(),
        false,
    );
    tree.button(
        NID_START_PLUS,
        layout::start_plus_rect(),
        "Nudge Cue Start +100ms",
        doc.active_cue().is_some(),
        false,
    );
    tree.button(
        NID_END_MINUS,
        layout::end_minus_rect(),
        "Nudge Cue End -100ms",
        doc.active_cue().is_some(),
        false,
    );
    tree.button(
        NID_END_PLUS,
        layout::end_plus_rect(),
        "Nudge Cue End +100ms",
        doc.active_cue().is_some(),
        false,
    );

    let cps_val = if let Some(cue) = doc.active_cue() {
        format!(
            "{} CPS ({})",
            format_tenths(cue.cps_tenths()),
            cue.cps_level().badge_label()
        )
    } else {
        String::from("0.0 CPS")
    };
    tree.label_val(NID_CPS_BADGE, layout::cps_badge_rect(), "CPS Readability", &cps_val);

    let active_text = doc.active_cue().map(|c| c.text.as_str()).unwrap_or("");
    tree.textbox(
        NID_CUE_TEXT_INPUT,
        layout::cue_text_input_rect(),
        "Cue Text",
        active_text,
        doc.focus == FocusField::CueText,
    );
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Audio Waveform Timeline (transport, zoom slider, scrubbable timeline slider)
    tree.button(NID_SEEK_START, layout::seek_start_rect(), "Seek to Start", true, false);
    tree.button(
        NID_PREV_CUE,
        layout::prev_cue_rect(),
        "Previous Cue",
        doc.selected_cue > 0,
        false,
    );
    tree.button(
        NID_NEXT_CUE,
        layout::next_cue_rect(),
        "Next Cue",
        doc.selected_cue + 1 < doc.cues.len(),
        false,
    );
    tree.button(
        NID_SEEK_END,
        layout::seek_end_rect(),
        "Seek to End",
        !doc.cues.is_empty(),
        false,
    );
    tree.button(
        NID_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Timeline Zoom Out",
        doc.timeline_zoom > MIN_TIMELINE_ZOOM,
        false,
    );
    let zoom_val = format!("{}%", doc.timeline_zoom * 100);
    tree.slider(
        NID_ZOOM_SLIDER,
        layout::zoom_label_rect(),
        "Timeline Zoom",
        &zoom_val,
        true,
        false,
    );
    tree.button(
        NID_ZOOM_IN,
        layout::zoom_in_rect(),
        "Timeline Zoom In",
        doc.timeline_zoom < MAX_TIMELINE_ZOOM,
        false,
    );

    let tl_val = format!(
        "{} / {} ({}%)",
        format_srt_time(doc.playhead_ms),
        format_srt_time(doc.total_duration_ms()),
        doc.timeline_zoom * 100
    );
    tree.push(
        NID_TIMELINE,
        Role::Slider,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_ADJUST
            | CAP_SET_VALUE
            | CAP_SCROLL
            | CAP_INVOKE
            | CAP_COMMAND,
        layout::timeline_interactive_rect(),
        "Audio Waveform Timeline",
        &tl_val,
    );

    // 5. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn scroll_cue_list_dir(doc: &mut SubDocument, dir: &str) -> bool {
    let d = dir.trim();
    if d.is_empty() {
        return false;
    }
    let max_scroll = doc.filtered_indices().len().saturating_sub(MAX_VISIBLE_CUE_ROWS);
    if d.eq_ignore_ascii_case("up") || d.eq_ignore_ascii_case("prev") || d.eq_ignore_ascii_case("page_up") {
        let step = if d.eq_ignore_ascii_case("page_up") { -6 } else { -2 };
        doc.scroll_list(step);
        return true;
    }
    if d.eq_ignore_ascii_case("down") || d.eq_ignore_ascii_case("next") || d.eq_ignore_ascii_case("page_down") {
        let step = if d.eq_ignore_ascii_case("page_down") { 6 } else { 2 };
        doc.scroll_list(step);
        return true;
    }
    if d.eq_ignore_ascii_case("top") || d.eq_ignore_ascii_case("home") || d.eq_ignore_ascii_case("min") {
        doc.list_scroll = 0;
        return true;
    }
    if d.eq_ignore_ascii_case("bottom") || d.eq_ignore_ascii_case("end") || d.eq_ignore_ascii_case("max") {
        doc.list_scroll = max_scroll;
        return true;
    }
    if let Some(delta) = parse_signed_i32(d) {
        doc.scroll_list(delta);
        return true;
    }
    false
}

fn adjust_playhead(doc: &mut SubDocument, arg: &str) -> bool {
    let t = arg.trim();
    if t.is_empty() {
        return false;
    }
    let total = doc.total_duration_ms();
    if t.eq_ignore_ascii_case("start") || t.eq_ignore_ascii_case("top") || t.eq_ignore_ascii_case("home") {
        doc.seek_start();
        return true;
    }
    if t.eq_ignore_ascii_case("end") || t.eq_ignore_ascii_case("bottom") {
        doc.seek_end();
        return true;
    }
    if t.eq_ignore_ascii_case("left") || t.eq_ignore_ascii_case("up") || t.eq_ignore_ascii_case("back") {
        doc.seek_ms(doc.playhead_ms.saturating_sub(500));
        doc.status = format!("Playhead seeked to {}", format_srt_time(doc.playhead_ms));
        return true;
    }
    if t.eq_ignore_ascii_case("right") || t.eq_ignore_ascii_case("down") || t.eq_ignore_ascii_case("forward") {
        doc.seek_ms(doc.playhead_ms.saturating_add(500));
        doc.status = format!("Playhead seeked to {}", format_srt_time(doc.playhead_ms));
        return true;
    }
    if let Some(next_ms) = parse_adjust_delta(t, doc.playhead_ms as i32, 500, 0, total as i32) {
        doc.seek_ms(next_ms as u32);
        doc.status = format!("Playhead seeked to {}", format_srt_time(doc.playhead_ms));
        return true;
    }
    if let Some(ms) = parse_seek_arg(t) {
        doc.seek_ms(ms);
        doc.status = format!("Playhead seeked to {}", format_srt_time(doc.playhead_ms));
        return true;
    }
    false
}

fn adjust_zoom(doc: &mut SubDocument, arg: &str) -> bool {
    let t = arg.trim();
    if t.is_empty() {
        return false;
    }
    if t.eq_ignore_ascii_case("in") {
        doc.adjust_timeline_zoom(1);
        return true;
    }
    if t.eq_ignore_ascii_case("out") {
        doc.adjust_timeline_zoom(-1);
        return true;
    }
    // Accept percentage like "200%" or "200"
    if let Some(pct_s) = t.strip_suffix('%') {
        if let Ok(pct) = pct_s.trim().parse::<u32>() {
            let z = (pct / 100).clamp(MIN_TIMELINE_ZOOM, MAX_TIMELINE_ZOOM);
            doc.set_timeline_zoom(z);
            return true;
        }
    }
    if let Some(val) = parse_adjust_delta(
        t,
        doc.timeline_zoom as i32,
        1,
        MIN_TIMELINE_ZOOM as i32,
        MAX_TIMELINE_ZOOM as i32,
    ) {
        doc.set_timeline_zoom(val as u32);
        return true;
    }
    false
}

fn parse_signed_i32(raw: &str) -> Option<i32> {
    let t = raw.trim();
    if let Some(rest) = t.strip_prefix('+') {
        rest.parse::<i32>().ok()
    } else {
        t.parse::<i32>().ok()
    }
}

fn unescape_cue_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn parse_toggle_arg(arg: &str, current: bool) -> Option<bool> {
    let t = arg.trim();
    if t.is_empty() || t.eq_ignore_ascii_case("toggle") {
        Some(!current)
    } else if t.eq_ignore_ascii_case("on") || t.eq_ignore_ascii_case("true") || t == "1" {
        Some(true)
    } else if t.eq_ignore_ascii_case("off") || t.eq_ignore_ascii_case("false") || t == "0" {
        Some(false)
    } else {
        None
    }
}

/// Execute a declarative command verb on `NID_APP_CTL`.
pub fn handle_app_command(
    doc: &mut SubDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    let ts = doc.clock_ms();
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "project.new") || verb_eq(verb, "new") {
        doc.new_blank_project();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "project.new", "subcraft", "blank project");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.demo") || verb_eq(verb, "demo") {
        doc.reload_showcase();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "project.demo", "subcraft", "reloaded showcase");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("File path set: {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "project.path", &doc.file_path, "updated");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.save") || verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        let path_copy = doc.file_path.clone();
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        } else {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "project.save", &path_copy, "saved");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.load") || verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        let path_copy = doc.file_path.clone();
        if let Err(e) = doc.load_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        } else {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "project.load", &path_copy, "loaded");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.srt") {
        if let Err(e) = doc.export_srt_to_fs(fs) {
            doc.status = format!("SRT export failed: {e}");
        } else {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.srt", "srt", "exported");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.ass") {
        if let Err(e) = doc.export_ass_to_fs(fs) {
            doc.status = format!("ASS export failed: {e}");
        } else {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.ass", "ass", "exported");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.vtt") {
        if let Err(e) = doc.export_vtt_to_fs(fs) {
            doc.status = format!("VTT export failed: {e}");
        } else {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.vtt", "vtt", "exported");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export.ffmpeg") {
        if let Err(e) = doc.export_ffmpeg_to_fs(fs) {
            doc.status = format!("FFmpeg script export failed: {e}");
        } else {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.ffmpeg", "ffmpeg", "exported");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.select") {
        let a = parse_kv_arg(args, "idx").unwrap_or(args).trim();
        if a.eq_ignore_ascii_case("prev") {
            doc.prev_cue();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.select", "prev", &format!("#{}", doc.selected_cue + 1));
            return SemanticOutcome::Ok;
        }
        if a.eq_ignore_ascii_case("next") {
            doc.next_cue();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.select", "next", &format!("#{}", doc.selected_cue + 1));
            return SemanticOutcome::Ok;
        }
        let Ok(one_based) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if one_based == 0 || one_based > doc.cues.len() {
            return SemanticOutcome::Unsupported;
        }
        doc.select_cue(one_based - 1);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.select", &format!("#{one_based}"), "selected");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.add") {
        doc.add_cue();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.add", &format!("#{}", doc.selected_cue + 1), &format!("total={}", doc.cues.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.duplicate") || verb_eq(verb, "cue.dup") {
        doc.duplicate_cue();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.duplicate", &format!("#{}", doc.selected_cue + 1), &format!("total={}", doc.cues.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.delete") || verb_eq(verb, "cue.del") {
        doc.delete_cue();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.delete", "cue", &format!("total={}", doc.cues.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.split") {
        doc.split_cue();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.split", &format!("#{}", doc.selected_cue + 1), &format!("total={}", doc.cues.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.merge") {
        doc.merge_with_next();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.merge", &format!("#{}", doc.selected_cue + 1), &format!("total={}", doc.cues.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.text") {
        let raw_txt = parse_kv_arg(args, "text").unwrap_or(args);
        if raw_txt.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let decoded = unescape_cue_newlines(raw_txt);
        doc.set_active_cue_text(&decoded);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.text", &format!("#{}", doc.selected_cue + 1), &format!("{} bytes", decoded.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.speaker") {
        let spk = parse_kv_arg(args, "name").unwrap_or(args).trim();
        if spk.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_active_cue_speaker(spk);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.speaker", &format!("#{}", doc.selected_cue + 1), spk);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.nudge_start") {
        let delta = if args.is_empty() {
            100
        } else {
            let Some(d) = parse_signed_i32(parse_kv_arg(args, "ms").unwrap_or(args)) else {
                return SemanticOutcome::Unsupported;
            };
            d
        };
        doc.nudge_start(delta);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.nudge_start", &format!("#{}", doc.selected_cue + 1), &format!("{delta:+}ms"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.nudge_end") {
        let delta = if args.is_empty() {
            100
        } else {
            let Some(d) = parse_signed_i32(parse_kv_arg(args, "ms").unwrap_or(args)) else {
                return SemanticOutcome::Unsupported;
            };
            d
        };
        doc.nudge_end(delta);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.nudge_end", &format!("#{}", doc.selected_cue + 1), &format!("{delta:+}ms"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "cue.shift") || verb_eq(verb, "shift") {
        let delta = if args.is_empty() {
            500
        } else {
            let Some(d) = parse_signed_i32(parse_kv_arg(args, "ms").unwrap_or(args)) else {
                return SemanticOutcome::Unsupported;
            };
            d
        };
        doc.shift_all(delta);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cue.shift", "all", &format!("{delta:+}ms"));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "search") {
        let q = parse_kv_arg(args, "query").unwrap_or(args).trim();
        if q.is_empty() || q.eq_ignore_ascii_case("clear") {
            doc.clear_search();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "search", "clear", "cleared");
        } else {
            doc.set_search_query(q);
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "search", q, &format!("{} hits", doc.filtered_indices().len()));
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "scroll") {
        let dir = parse_kv_arg(args, "dir").unwrap_or(args);
        if scroll_cue_list_dir(doc, dir) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "scroll", "cue_list", dir.trim());
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "stage.aspect") || verb_eq(verb, "aspect") {
        let a = args.trim();
        let next = if a.eq_ignore_ascii_case("16:9") || a.eq_ignore_ascii_case("wide") {
            AspectMode::Wide16x9
        } else if a.eq_ignore_ascii_case("9:16") || a.eq_ignore_ascii_case("shorts") {
            AspectMode::Shorts9x16
        } else if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
            if doc.aspect == AspectMode::Wide16x9 {
                AspectMode::Shorts9x16
            } else {
                AspectMode::Wide16x9
            }
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_aspect(next);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage.aspect", next.label(), "switched");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stage.preset") || verb_eq(verb, "preset") {
        let a = args.trim();
        let next = if let Ok(idx) = a.parse::<usize>() {
            if idx >= StylePreset::ALL.len() {
                return SemanticOutcome::Unsupported;
            }
            StylePreset::ALL[idx]
        } else if a.eq_ignore_ascii_case("shorts") || a.eq_ignore_ascii_case("shorts_bold_pop") {
            StylePreset::ShortsBoldPop
        } else if a.eq_ignore_ascii_case("netflix") || a.eq_ignore_ascii_case("netflix_clean") {
            StylePreset::NetflixClean
        } else if a.eq_ignore_ascii_case("cinema") || a.eq_ignore_ascii_case("cinema_yellow") {
            StylePreset::CinemaYellow
        } else if a.eq_ignore_ascii_case("karaoke") || a.eq_ignore_ascii_case("karaoke_cyan") {
            StylePreset::KaraokeCyan
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_preset(next);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage.preset", next.as_id(), "applied");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stage.align") || verb_eq(verb, "align") {
        let a = args.trim();
        let next = if a.eq_ignore_ascii_case("top") {
            AlignMode::Top
        } else if a.eq_ignore_ascii_case("center") || a.eq_ignore_ascii_case("mid") {
            AlignMode::Center
        } else if a.eq_ignore_ascii_case("bottom") || a.eq_ignore_ascii_case("bot") {
            AlignMode::Bottom
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_align(next);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage.align", next.as_id(), "applied");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stage.box") || verb_eq(verb, "box") {
        let Some(target) = parse_toggle_arg(args, doc.show_box) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.show_box != target {
            doc.toggle_box();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage.box", "box", if doc.show_box { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stage.karaoke") || verb_eq(verb, "karaoke") {
        let Some(target) = parse_toggle_arg(args, doc.karaoke_active) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.karaoke_active != target {
            doc.toggle_karaoke();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "stage.karaoke", "karaoke", if doc.karaoke_active { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "play") {
        let Some(target) = parse_toggle_arg(args, doc.playing) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.playing != target {
            doc.toggle_play();
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "play", "timeline", if doc.playing { "playing" } else { "paused" });
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "seek") {
        let a = parse_kv_arg(args, "ms").unwrap_or(args);
        if adjust_playhead(doc, a) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "seek", "playhead", &format_srt_time(doc.playhead_ms));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "zoom") {
        if adjust_zoom(doc, args) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "zoom", "timeline", &format!("{}%", doc.timeline_zoom * 100));
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "doc", &doc.status.clone());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "doc", &doc.status.clone());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        doc.status = format!(
            "SubCraft commands ({}): project.*, export.srt/ass/vtt/ffmpeg, cue.*, stage.*, play, seek, zoom, undo/redo, schema, status",
            COMMANDS.len()
        );
        doc.sem_log.log_state(ts, "cmd.help", "subcraft", "listed commands");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: subcraft v{} ({} cmds, {} bytes JSON)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            json.len()
        );
        doc.sem_log.log_state(ts, "cmd.schema", "subcraft", &format!("{}B", json.len()));
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        let log_tail = doc.sem_log.summary_text();
        doc.status = format!(
            "SubCraft: Cue #{}/{} | @{} | {} {} | {} | log: {}",
            doc.selected_cue + 1,
            doc.cues.len(),
            format_srt_time(doc.playhead_ms),
            doc.aspect.label(),
            doc.preset.spec().short_name,
            if doc.playing { "PLAY" } else { "PAUSED" },
            if log_tail.is_empty() { "clean" } else { &log_tail }
        );
        doc.sem_log.log_state(ts, "cmd.status", "subcraft", "reported status");
        return SemanticOutcome::Ok;
    }

    doc.status = format!("Unknown command '{}' (try 'help')", verb);
    doc.sem_log
        .log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown command");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly
/// against `SubDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut SubDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 1. Command & SetValue fallback on NID_APP_CTL
    match action {
        SemanticAction::Command(cmd) => {
            if node_id == NID_APP_CTL || node_id == NID_STAGE_PREVIEW || node_id == NID_TIMELINE {
                return handle_app_command(doc, fs, cmd);
            }
            return SemanticOutcome::Unsupported;
        }
        SemanticAction::SetValue(val) if node_id == NID_APP_CTL => {
            return handle_app_command(doc, fs, val);
        }
        SemanticAction::Focus => {
            return match node_id {
                NID_APP_CTL | NID_STAGE_PREVIEW | NID_CUE_LIST | NID_TIMELINE
                | NID_ZOOM_SLIDER => {
                    doc.focus = FocusField::None;
                    SemanticOutcome::Ok
                }
                NID_SEARCH_INPUT => {
                    doc.focus = FocusField::Search;
                    SemanticOutcome::Ok
                }
                NID_CUE_TEXT_INPUT => {
                    doc.focus = FocusField::CueText;
                    SemanticOutcome::Ok
                }
                NID_PATH_INPUT => {
                    doc.focus = FocusField::FilePath;
                    SemanticOutcome::Ok
                }
                NID_NEW..=NID_PLAY_PAUSE
                | NID_CLEAR_SEARCH..=NID_SCROLL_DOWN
                | NID_ALIGN_BASE..=52
                | NID_PRESET_BASE..=58
                | NID_START_MINUS..=NID_END_PLUS
                | NID_SEEK_START..=NID_ZOOM_IN => SemanticOutcome::Ok,
                id if (NID_CUE_ROW_BASE..NID_CUE_ROW_BASE + MAX_VISIBLE_CUE_ROWS as u32)
                    .contains(&id) =>
                {
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::NotFound,
            };
        }
        SemanticAction::Scroll(dir) => {
            return match node_id {
                NID_APP_CTL | NID_CUE_LIST => {
                    if scroll_cue_list_dir(doc, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                id if (NID_CUE_ROW_BASE..NID_CUE_ROW_BASE + MAX_VISIBLE_CUE_ROWS as u32)
                    .contains(&id) =>
                {
                    if scroll_cue_list_dir(doc, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_TIMELINE | NID_STAGE_PREVIEW => {
                    if adjust_playhead(doc, dir) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        SemanticAction::Adjust(delta) => {
            return match node_id {
                NID_ZOOM_SLIDER => {
                    if adjust_zoom(doc, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_TIMELINE | NID_STAGE_PREVIEW => {
                    if adjust_playhead(doc, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_CUE_LIST => {
                    if scroll_cue_list_dir(doc, delta) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_START_MINUS | NID_START_PLUS => {
                    if let Some(ms) = parse_signed_i32(delta) {
                        doc.nudge_start(ms);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_END_MINUS | NID_END_PLUS => {
                    if let Some(ms) = parse_signed_i32(delta) {
                        doc.nudge_end(ms);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                NID_SHIFT_MINUS | NID_SHIFT_PLUS => {
                    if let Some(ms) = parse_signed_i32(delta) {
                        doc.shift_all(ms);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        _ => {}
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL if is_click => handle_app_command(doc, fs, "status"),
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
            if let Err(e) = doc.load_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SRT if is_click => {
            if let Err(e) = doc.export_srt_to_fs(fs) {
                doc.status = format!("SRT export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_ASS if is_click => {
            if let Err(e) = doc.export_ass_to_fs(fs) {
                doc.status = format!("ASS export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_VTT if is_click => {
            if let Err(e) = doc.export_vtt_to_fs(fs) {
                doc.status = format!("VTT export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_FFMPEG if is_click => {
            if let Err(e) = doc.export_ffmpeg_to_fs(fs) {
                doc.status = format!("FFmpeg script export failed: {e}");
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
        NID_SHIFT_MINUS if is_click => {
            doc.shift_all(-500);
            SemanticOutcome::Ok
        }
        NID_SHIFT_PLUS if is_click => {
            doc.shift_all(500);
            SemanticOutcome::Ok
        }
        NID_ASPECT_16_9 if is_click => {
            doc.set_aspect(AspectMode::Wide16x9);
            SemanticOutcome::Ok
        }
        NID_ASPECT_9_16 if is_click => {
            doc.set_aspect(AspectMode::Shorts9x16);
            SemanticOutcome::Ok
        }
        NID_ASPECT_16_9 | NID_ASPECT_9_16 if matches!(action, SemanticAction::Toggle) => {
            let next = if doc.aspect == AspectMode::Wide16x9 {
                AspectMode::Shorts9x16
            } else {
                AspectMode::Wide16x9
            };
            doc.set_aspect(next);
            SemanticOutcome::Ok
        }
        NID_TOGGLE_BOX if is_toggle => {
            doc.toggle_box();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_KARAOKE if is_toggle => {
            doc.toggle_karaoke();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_toggle || is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        NID_SEARCH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_search_query(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Search;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_SEARCH if is_click => {
            doc.clear_search();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_ADD_CUE if is_click => {
            doc.add_cue();
            SemanticOutcome::Ok
        }
        NID_DUP_CUE if is_click => {
            doc.duplicate_cue();
            SemanticOutcome::Ok
        }
        NID_DEL_CUE if is_click => {
            doc.delete_cue();
            SemanticOutcome::Ok
        }
        NID_SPLIT_CUE if is_click => {
            doc.split_cue();
            SemanticOutcome::Ok
        }
        NID_MERGE_CUE if is_click => {
            doc.merge_with_next();
            SemanticOutcome::Ok
        }
        NID_SCROLL_UP if is_click => {
            doc.scroll_list(-2);
            SemanticOutcome::Ok
        }
        NID_SCROLL_DOWN if is_click => {
            doc.scroll_list(2);
            SemanticOutcome::Ok
        }
        NID_CUE_LIST if is_click => SemanticOutcome::Ok,
        id if (NID_CUE_ROW_BASE..NID_CUE_ROW_BASE + MAX_VISIBLE_CUE_ROWS as u32).contains(&id)
            && is_click =>
        {
            let vis_row = (id - NID_CUE_ROW_BASE) as usize;
            let visible = doc.visible_filtered_slice();
            if let Some(&cue_idx) = visible.get(vis_row) {
                doc.select_cue(cue_idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_ALIGN_BASE..NID_ALIGN_BASE + 3).contains(&id) && is_click => {
            let idx = (id - NID_ALIGN_BASE) as usize;
            doc.set_align(AlignMode::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_STAGE_PREVIEW => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_play();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(ts) => {
                if let Some(ms) = parse_seek_arg(ts) {
                    doc.seek_ms(ms);
                    doc.status = format!("Stage seeked to {}", format_srt_time(doc.playhead_ms));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&id) && is_click => {
            doc.set_preset(StylePreset::from_index((id - NID_PRESET_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_START_MINUS if is_click => {
            doc.nudge_start(-100);
            SemanticOutcome::Ok
        }
        NID_START_PLUS if is_click => {
            doc.nudge_start(100);
            SemanticOutcome::Ok
        }
        NID_END_MINUS if is_click => {
            doc.nudge_end(-100);
            SemanticOutcome::Ok
        }
        NID_END_PLUS if is_click => {
            doc.nudge_end(100);
            SemanticOutcome::Ok
        }
        NID_CUE_TEXT_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_active_cue_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::CueText;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("File path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SEEK_START if is_click => {
            doc.seek_start();
            SemanticOutcome::Ok
        }
        NID_PREV_CUE if is_click => {
            doc.prev_cue();
            SemanticOutcome::Ok
        }
        NID_NEXT_CUE if is_click => {
            doc.next_cue();
            SemanticOutcome::Ok
        }
        NID_SEEK_END if is_click => {
            doc.seek_end();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.adjust_timeline_zoom(-1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_IN if is_click => {
            doc.adjust_timeline_zoom(1);
            SemanticOutcome::Ok
        }
        NID_ZOOM_SLIDER => match action {
            SemanticAction::SetValue(arg) => {
                if adjust_zoom(doc, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                let next = if doc.timeline_zoom >= MAX_TIMELINE_ZOOM {
                    MIN_TIMELINE_ZOOM
                } else {
                    doc.timeline_zoom + 1
                };
                doc.set_timeline_zoom(next);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE => match action {
            SemanticAction::SetValue(arg) => {
                if adjust_playhead(doc, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_play();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}

fn parse_seek_arg(raw: &str) -> Option<u32> {
    let t = raw.trim();
    if let Ok(ms) = t.parse::<u32>() {
        return Some(ms);
    }
    parse_timestamp_ms(t)
}
