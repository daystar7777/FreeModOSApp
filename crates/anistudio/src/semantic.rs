//! AniStudio Pro — OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{AniDocument, FocusField, Tool, MAX_TIMELINE_COLS};
use crate::layout::{self, APP_CTL_RECT, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{smooth_brush_stroke, swatch_name, Pt, ShapeKind, LAYER_COUNT, SWATCH_COUNT};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_GIF: u32 = 13;
pub const NID_EXPORT_SVG: u32 = 14;
pub const NID_EXPORT_SHEET: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_DEL_SHAPE: u32 = 18;
pub const NID_ONION_SKIN: u32 = 19;
pub const NID_AUTO_TWEEN: u32 = 20;
pub const NID_FPS_6: u32 = 21;
pub const NID_FPS_12: u32 = 22;
pub const NID_FPS_24: u32 = 23;
pub const NID_LOOP: u32 = 24;
pub const NID_PLAY_PAUSE: u32 = 25;

pub const NID_TOOL_BASE: u32 = 30; // 30..=36 (7 tools)
pub const NID_FILL_TOGGLE: u32 = 37;
pub const NID_SWATCH_BASE: u32 = 40; // 40..=47 (8 swatches)
pub const NID_STROKE_DOWN: u32 = 48;
pub const NID_STROKE_UP: u32 = 49;
pub const NID_STAR_MODE: u32 = 50;
pub const NID_ADD_SHAPE: u32 = 51;
pub const NID_STROKE_SLIDER: u32 = 52;
pub const NID_PLAYHEAD_SLIDER: u32 = 54;

pub const NID_SEL_INFO: u32 = 55;
pub const NID_DUP_SHAPE: u32 = 56;
pub const NID_FRONT_SHAPE: u32 = 57;
pub const NID_BACK_SHAPE: u32 = 58;
pub const NID_RESET_DEMO: u32 = 59;
pub const NID_CLEAR_CELL: u32 = 60;
pub const NID_PATH_INPUT: u32 = 61;

pub const NID_FIRST_FRAME: u32 = 65;
pub const NID_PREV_FRAME: u32 = 66;
pub const NID_NEXT_FRAME: u32 = 67;
pub const NID_LAST_FRAME: u32 = 68;
pub const NID_ADD_BLANK_FRAME: u32 = 69;
pub const NID_DUP_FRAME: u32 = 70;
pub const NID_DEL_FRAME: u32 = 71;
pub const NID_TIMELINE_PREV_PAGE: u32 = 72;
pub const NID_TIMELINE_NEXT_PAGE: u32 = 73;
pub const NID_LAYERS_LIST: u32 = 74;

pub const NID_LAYER_VIS_BASE: u32 = 75; // 75..=77
pub const NID_LAYER_SEL_BASE: u32 = 80; // 80..=82
pub const NID_TIMELINE_SCROLL: u32 = 88;
pub const NID_FRAME_CELL_BASE: u32 = 90; // 90..=105 (up to 16 visible frame cells on active layer)

pub const NID_STAGE: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<select|brush|line|rect|ellipse|star|eraser>",
        summary: "Select active drawing tool",
    },
    CommandSpec {
        verb: "draw",
        args: "<rect|ellipse|line|star|hex|brush|quick> [x=N y=N w=N h=N]",
        summary: "Create vector shape on active layer & frame",
    },
    CommandSpec {
        verb: "move",
        args: "dx=<N> dy=<N>",
        summary: "Nudge selected shape by delta px",
    },
    CommandSpec {
        verb: "color",
        args: "<0..7|name>",
        summary: "Select color swatch",
    },
    CommandSpec {
        verb: "stroke",
        args: "<+N|-N|=N|1..12>",
        summary: "Adjust stroke width in px",
    },
    CommandSpec {
        verb: "fill",
        args: "<on|off|toggle>",
        summary: "Toggle shape fill vs outline",
    },
    CommandSpec {
        verb: "star_mode",
        args: "<star|hex|toggle>",
        summary: "Switch 5-Point Star vs Hexagon",
    },
    CommandSpec {
        verb: "shape.duplicate",
        args: "",
        summary: "Duplicate selected shape",
    },
    CommandSpec {
        verb: "shape.delete",
        args: "",
        summary: "Delete selected shape",
    },
    CommandSpec {
        verb: "shape.front",
        args: "",
        summary: "Bring selected shape to front",
    },
    CommandSpec {
        verb: "shape.back",
        args: "",
        summary: "Send selected shape to back",
    },
    CommandSpec {
        verb: "shape.select",
        args: "<idx|last|none>",
        summary: "Select shape on active layer",
    },
    CommandSpec {
        verb: "cell.clear",
        args: "",
        summary: "Clear active layer on current frame",
    },
    CommandSpec {
        verb: "frame.select",
        args: "<1..N|first|prev|next|last>",
        summary: "Jump playhead to frame",
    },
    CommandSpec {
        verb: "frame.add",
        args: "",
        summary: "Insert blank frame after playhead",
    },
    CommandSpec {
        verb: "frame.duplicate",
        args: "",
        summary: "Duplicate current frame (F6)",
    },
    CommandSpec {
        verb: "frame.delete",
        args: "",
        summary: "Delete current frame",
    },
    CommandSpec {
        verb: "tween",
        args: "",
        summary: "Auto Tween between keyframes",
    },
    CommandSpec {
        verb: "timeline.scroll",
        args: "<left|right|top|bottom|+N|-N>",
        summary: "Scroll timeline viewport",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<0..2|bg|char|fx>",
        summary: "Select active animation layer",
    },
    CommandSpec {
        verb: "layer.visible",
        args: "<0..2|bg|char|fx> [on|off|toggle]",
        summary: "Toggle or set layer visibility",
    },
    CommandSpec {
        verb: "play",
        args: "<on|off|toggle>",
        summary: "Play or pause animation",
    },
    CommandSpec {
        verb: "fps",
        args: "<6|12|24|inc|dec>",
        summary: "Set playback FPS",
    },
    CommandSpec {
        verb: "loop",
        args: "<on|off|toggle>",
        summary: "Toggle loop playback",
    },
    CommandSpec {
        verb: "onion",
        args: "<on|off|toggle>",
        summary: "Toggle Onion Skinning",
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
        verb: "project.new",
        args: "",
        summary: "Start new blank project",
    },
    CommandSpec {
        verb: "project.demo",
        args: "",
        summary: "Load 12-frame showcase demo",
    },
    CommandSpec {
        verb: "project.path",
        args: "<PATH>",
        summary: "Set .ani.json project path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save .ani.json project",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load .ani.json project",
    },
    CommandSpec {
        verb: "export",
        args: "<gif|svg|sheet>",
        summary: "Export GIF89a, SMIL SVG, or PNG sheet",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full animation status",
    },
];

/// Compute how many frame columns are visible in the current timeline viewport.
pub fn visible_timeline_cols(doc: &AniDocument) -> usize {
    doc.frames
        .len()
        .saturating_sub(doc.timeline_scroll)
        .min(MAX_TIMELINE_COLS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for AniStudio Pro.
pub fn schema_json(doc: &AniDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("anistudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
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

/// Build the complete bounded (`<= 96` nodes) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &AniDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();

    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "F{}/{} {}fps {} | tool={} layer={} onion={}",
        doc.current_frame + 1,
        doc.frames.len(),
        doc.fps,
        if doc.playing { "PLAY" } else { "PAUSE" },
        doc.tool.short_label(),
        doc.layers[doc.active_layer].name,
        if doc.onion_skin { "on" } else { "off" },
    );
    tree.app_control(APP_CTL_RECT, "AniStudio Control", &ctl_summary);

    // 1. Top Toolbar (16 interactive nodes)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Project", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.ani.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.ani.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Animated SVG", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Spritesheet", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DEL_SHAPE, layout::del_shape_rect(), "Delete Shape", has_sel, false);

    tree.checkbox(NID_ONION_SKIN, layout::onion_rect(), "Onion Skinning (O)", doc.onion_skin, true);
    tree.button(NID_AUTO_TWEEN, layout::tween_rect(), "Auto Tween", doc.frames.len() >= 2, false);

    tree.button(NID_FPS_6, layout::fps6_rect(), "6 FPS", true, doc.fps == 6);
    tree.button(NID_FPS_12, layout::fps12_rect(), "12 FPS", true, doc.fps == 12);
    tree.button(NID_FPS_24, layout::fps24_rect(), "24 FPS", true, doc.fps == 24);

    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    let play_lbl = if doc.playing { "Pause Animation (Space)" } else { "Play Animation (Space)" };
    tree.button(NID_PLAY_PAUSE, layout::play_rect(), play_lbl, true, doc.playing);

    // 2. Left Tool Rail (21 interactive nodes incl. Stroke Width slider)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + i as u32, layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.checkbox(NID_FILL_TOGGLE, layout::fill_toggle_rect(), "Fill Shapes", doc.fill_enabled, true);

    for i in 0..SWATCH_COUNT {
        let lbl = format!("Color Swatch: {}", swatch_name(i));
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.swatch_idx == i,
        );
    }
    tree.slider(
        NID_STROKE_SLIDER,
        layout::stroke_width_slider_rect(),
        "Stroke Width",
        &format!("{}px", doc.stroke_width as i32),
        true,
        false,
    );
    tree.button(
        NID_STROKE_DOWN,
        layout::stroke_down_rect(),
        "Decrease Stroke Width",
        doc.stroke_width > 1.0,
        false,
    );
    tree.button(
        NID_STROKE_UP,
        layout::stroke_up_rect(),
        "Increase Stroke Width",
        doc.stroke_width < 12.0,
        false,
    );
    tree.button(
        NID_STAR_MODE,
        layout::star_mode_rect(),
        if doc.star_mode { "Shape: 5-Point Star" } else { "Shape: Hexagon" },
        true,
        doc.star_mode,
    );
    let add_lbl = format!("Add {} Shape", doc.tool.name());
    tree.button(NID_ADD_SHAPE, layout::add_shape_rect(), &add_lbl, true, false);

    // 3. Right Inspector (Playhead slider + Selection info + 6 interactive controls)
    tree.slider(
        NID_PLAYHEAD_SLIDER,
        layout::frame_info_rect(),
        "Playhead Frame",
        &format!("{}/{} ({} FPS)", doc.current_frame + 1, doc.frames.len(), doc.fps),
        true,
        false,
    );
    let sel_val = if let Some(sh) = doc.selected_shape() {
        let bb = sh.bbox();
        format!(
            "{} #{} ({},{}) {}x{} W:{}px",
            sh.kind.type_name(),
            sh.id,
            bb.min_x as i32,
            bb.min_y as i32,
            bb.width() as i32,
            bb.height() as i32,
            sh.stroke_width as i32
        )
    } else {
        format!(
            "Frame {}/{} | Layer: {} | {} objs",
            doc.current_frame + 1,
            doc.frames.len(),
            doc.layers[doc.active_layer].name,
            doc.total_shapes_in_current_frame()
        )
    };
    tree.label_val(NID_SEL_INFO, layout::sel_info_rect(), "Selection", &sel_val);
    tree.button(NID_DUP_SHAPE, layout::dup_shape_rect(), "Duplicate Shape", has_sel, false);
    tree.button(NID_FRONT_SHAPE, layout::front_shape_rect(), "Bring Shape to Front", has_sel, false);
    tree.button(NID_BACK_SHAPE, layout::back_shape_rect(), "Send Shape to Back", has_sel, false);
    tree.button(NID_RESET_DEMO, layout::reset_demo_rect(), "Reset 12-Frame Demo", true, false);
    tree.button(NID_CLEAR_CELL, layout::clear_cell_rect(), "Clear Active Layer Cell", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Multi-Layer Timeline Controls + ScrollAreas with `list_item_in` children
    tree.button(NID_FIRST_FRAME, layout::first_frame_rect(), "First Frame", doc.current_frame > 0, false);
    tree.button(NID_PREV_FRAME, layout::prev_frame_rect(), "Previous Frame", doc.frames.len() > 1, false);
    tree.button(NID_NEXT_FRAME, layout::next_frame_rect(), "Next Frame", doc.frames.len() > 1, false);
    tree.button(
        NID_LAST_FRAME,
        layout::last_frame_rect(),
        "Last Frame",
        doc.current_frame + 1 < doc.frames.len(),
        false,
    );
    tree.button(NID_ADD_BLANK_FRAME, layout::add_blank_frame_rect(), "Insert Blank Frame", true, false);
    tree.button(NID_DUP_FRAME, layout::dup_frame_rect(), "Duplicate Frame (F6)", true, false);
    tree.button(NID_DEL_FRAME, layout::del_frame_rect(), "Delete Frame", true, false);
    tree.button(
        NID_TIMELINE_PREV_PAGE,
        layout::timeline_prev_page_rect(),
        "Timeline Previous Page",
        doc.timeline_scroll > 0,
        false,
    );
    tree.button(
        NID_TIMELINE_NEXT_PAGE,
        layout::timeline_next_page_rect(),
        "Timeline Next Page",
        doc.timeline_scroll + MAX_TIMELINE_COLS < doc.frames.len(),
        false,
    );

    tree.scrollarea(
        NID_LAYERS_LIST,
        layout::layers_list_rect(),
        "Animation Layers",
        &format!("{} ({} layers)", doc.layers[doc.active_layer].name, LAYER_COUNT),
    );
    for li in 0..LAYER_COUNT {
        let lm = &doc.layers[li];
        let vis_lbl = format!("Toggle Layer Visibility: {}", lm.name);
        tree.checkbox(
            NID_LAYER_VIS_BASE + li as u32,
            layout::layer_vis_rect(li),
            &vis_lbl,
            lm.visible,
            true,
        );
        let cnt = doc.frames[doc.current_frame].layers[li].len();
        let val = format!("{cnt} objs{}", if lm.visible { "" } else { " (hidden)" });
        tree.list_item_in(
            NID_LAYER_SEL_BASE + li as u32,
            NID_LAYERS_LIST,
            layout::layer_select_rect(li),
            &lm.name,
            &val,
            doc.active_layer == li,
        );
    }

    // Active layer's visible frame cells (up to 16) under NID_TIMELINE_SCROLL
    let vis_cols = visible_timeline_cols(doc);
    tree.scrollarea(
        NID_TIMELINE_SCROLL,
        layout::timeline_frames_rect(),
        "Timeline Frames",
        &format!(
            "F{}-F{} of {}",
            doc.timeline_scroll + 1,
            doc.timeline_scroll + vis_cols,
            doc.frames.len()
        ),
    );
    for col in 0..vis_cols {
        let fidx = doc.timeline_scroll + col;
        let lbl = format!("Frame {}", fidx + 1);
        let cnt = doc.frames[fidx].layers[doc.active_layer].len();
        let val = format!("{cnt} objs");
        tree.list_item_in(
            NID_FRAME_CELL_BASE + col as u32,
            NID_TIMELINE_SCROLL,
            layout::frame_cell_rect(doc.active_layer, col),
            &lbl,
            &val,
            doc.current_frame == fidx,
        );
    }

    // 5. Center Stage Canvas (Role::Canvas, CAP_COMMAND | CAP_SCROLL) & Status Bar
    let stage_val = format!(
        "{}x{} | F{}/{} | {} FPS | Onion:{} | Tool:{} | Layer:{}",
        doc.width,
        doc.height,
        doc.current_frame + 1,
        doc.frames.len(),
        doc.fps,
        if doc.onion_skin { "ON" } else { "OFF" },
        doc.tool.name(),
        doc.layers[doc.active_layer].name
    );
    tree.canvas(
        NID_STAGE,
        VIEWPORT_RECT,
        "Animation Stage",
        &stage_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote_arg(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_arg(s: &str) -> Option<bool> {
    let t = s.trim();
    if verb_eq(t, "on") || verb_eq(t, "true") || verb_eq(t, "1") || verb_eq(t, "yes") {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || verb_eq(t, "0") || verb_eq(t, "no") {
        Some(false)
    } else {
        None
    }
}

fn parse_tool_arg(arg: &str) -> Option<Tool> {
    let t = arg.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return Tool::ALL.get(idx).copied();
    }
    if verb_eq(t, "select") || verb_eq(t, "sel") || verb_eq(t, "v") {
        Some(Tool::Select)
    } else if verb_eq(t, "brush") || verb_eq(t, "brsh") || verb_eq(t, "b") {
        Some(Tool::Brush)
    } else if verb_eq(t, "line") || verb_eq(t, "l") {
        Some(Tool::Line)
    } else if verb_eq(t, "rect") || verb_eq(t, "rectangle") || verb_eq(t, "r") {
        Some(Tool::Rect)
    } else if verb_eq(t, "ellipse") || verb_eq(t, "oval") || verb_eq(t, "circle") || verb_eq(t, "e") {
        Some(Tool::Ellipse)
    } else if verb_eq(t, "star") || verb_eq(t, "starpoly") || verb_eq(t, "poly") || verb_eq(t, "hex") || verb_eq(t, "s") {
        Some(Tool::StarPoly)
    } else if verb_eq(t, "eraser") || verb_eq(t, "erase") || verb_eq(t, "x") {
        Some(Tool::Eraser)
    } else {
        None
    }
}

fn parse_layer_arg(arg: &str) -> Option<usize> {
    let t = arg.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < LAYER_COUNT).then_some(idx);
    }
    if verb_eq(t, "bg") || verb_eq(t, "background") {
        Some(0)
    } else if verb_eq(t, "char") || verb_eq(t, "character") {
        Some(1)
    } else if verb_eq(t, "fx") || verb_eq(t, "effects") {
        Some(2)
    } else {
        None
    }
}

fn parse_swatch_arg(arg: &str) -> Option<usize> {
    let t = arg.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < SWATCH_COUNT).then_some(idx);
    }
    for i in 0..SWATCH_COUNT {
        let nm = swatch_name(i);
        if nm.eq_ignore_ascii_case(t)
            || nm
                .split_whitespace()
                .any(|w| w.eq_ignore_ascii_case(t))
        {
            return Some(i);
        }
    }
    None
}

fn apply_stroke_arg(doc: &mut AniDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    let clean = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix("PX"))
        .unwrap_or(s)
        .trim();
    let cur = doc.stroke_width as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 1, 1, 12) else {
        return SemanticOutcome::Unsupported;
    };
    let delta = (next - cur) as f32;
    doc.adjust_stroke_width(delta);
    SemanticOutcome::Ok
}

fn apply_playhead_arg(doc: &mut AniDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() || doc.frames.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "first") || verb_eq(s, "home") || verb_eq(s, "top") {
        doc.first_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "last") || verb_eq(s, "end") || verb_eq(s, "bottom") {
        doc.last_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") || verb_eq(s, "left") || verb_eq(s, "up") {
        doc.prev_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "next") || verb_eq(s, "right") || verb_eq(s, "down") {
        doc.next_frame();
        return SemanticOutcome::Ok;
    }
    // 1-based frame number or relative +/- delta
    let cur_1 = (doc.current_frame + 1) as i32;
    let max_1 = doc.frames.len() as i32;
    let Some(next_1) = parse_adjust_delta(s, cur_1, 1, 1, max_1) else {
        return SemanticOutcome::Unsupported;
    };
    doc.select_frame((next_1 - 1) as usize);
    SemanticOutcome::Ok
}

fn handle_timeline_scroll(doc: &mut AniDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.frames.len().saturating_sub(MAX_TIMELINE_COLS);
    if verb_eq(s, "left") || verb_eq(s, "up") || verb_eq(s, "prev") {
        doc.scroll_timeline(-4);
    } else if verb_eq(s, "right") || verb_eq(s, "down") || verb_eq(s, "next") {
        doc.scroll_timeline(4);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_timeline(-(MAX_TIMELINE_COLS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_timeline(MAX_TIMELINE_COLS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.timeline_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.timeline_scroll = max_scroll;
    } else if let Some(v) =
        parse_adjust_delta(s, doc.timeline_scroll as i32, 4, 0, max_scroll as i32)
    {
        doc.timeline_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Timeline scroll {}/{}", doc.timeline_scroll, max_scroll);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `AniDocument` + `FsBackend`.
pub fn execute_command(
    doc: &mut AniDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, rest) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tool") {
        let Some(t) = parse_tool_arg(rest) else {
            return SemanticOutcome::Unsupported;
        };
        doc.tool = t;
        doc.status = format!("Tool: {}", t.name());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draw") {
        let (shape_kw, kvs) = parse_command_line(rest);
        if shape_kw.is_empty() || verb_eq(shape_kw, "quick") {
            doc.add_quick_shape();
            return SemanticOutcome::Ok;
        }
        let x = parse_kv_arg(kvs, "x").and_then(|v| v.parse::<i32>().ok()).unwrap_or(160) as f32;
        let y = parse_kv_arg(kvs, "y").and_then(|v| v.parse::<i32>().ok()).unwrap_or(110) as f32;
        let w = parse_kv_arg(kvs, "w").and_then(|v| v.parse::<i32>().ok()).unwrap_or(80).max(4) as f32;
        let h = parse_kv_arg(kvs, "h").and_then(|v| v.parse::<i32>().ok()).unwrap_or(60).max(4) as f32;
        let kind = if verb_eq(shape_kw, "rect") || verb_eq(shape_kw, "rectangle") {
            ShapeKind::Rect { x, y, w, h }
        } else if verb_eq(shape_kw, "ellipse") || verb_eq(shape_kw, "oval") || verb_eq(shape_kw, "circle") {
            ShapeKind::Ellipse {
                cx: x + w * 0.5,
                cy: y + h * 0.5,
                rx: w * 0.5,
                ry: h * 0.5,
            }
        } else if verb_eq(shape_kw, "line") {
            ShapeKind::Line {
                x1: x,
                y1: y,
                x2: x + w,
                y2: y + h,
            }
        } else if verb_eq(shape_kw, "star") {
            let r = (w.min(h) * 0.5).max(8.0);
            ShapeKind::StarPoly {
                cx: x + w * 0.5,
                cy: y + h * 0.5,
                outer_r: r,
                inner_r: r * 0.44,
                points: 5,
                rotation_deg: 0.0,
            }
        } else if verb_eq(shape_kw, "hex") || verb_eq(shape_kw, "polygon") {
            let r = (w.min(h) * 0.5).max(8.0);
            ShapeKind::StarPoly {
                cx: x + w * 0.5,
                cy: y + h * 0.5,
                outer_r: r,
                inner_r: r,
                points: 6,
                rotation_deg: 0.0,
            }
        } else if verb_eq(shape_kw, "brush") {
            ShapeKind::Brush {
                pts: smooth_brush_stroke(&[
                    Pt::new(x, y + h * 0.5),
                    Pt::new(x + w * 0.33, y),
                    Pt::new(x + w * 0.66, y + h),
                    Pt::new(x + w, y + h * 0.4),
                ]),
            }
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.add_shape_kind(kind);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") {
        let dx_s = parse_kv_arg(rest, "dx");
        let dy_s = parse_kv_arg(rest, "dy");
        if dx_s.is_none() && dy_s.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = match dx_s {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n as f32,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0.0,
        };
        let dy = match dy_s {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n as f32,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0.0,
        };
        return if doc.nudge_selected(dx, dy) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "color") || verb_eq(verb, "swatch") {
        let Some(idx) = parse_swatch_arg(rest) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_swatch(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stroke") || verb_eq(verb, "width") {
        return apply_stroke_arg(doc, rest);
    }

    if verb_eq(verb, "fill") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            doc.toggle_fill();
            return SemanticOutcome::Ok;
        }
        let Some(on) = parse_bool_arg(arg) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.fill_enabled != on {
            doc.toggle_fill();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "star_mode") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            doc.toggle_star_mode();
            return SemanticOutcome::Ok;
        }
        if verb_eq(arg, "star") || verb_eq(arg, "5-star") {
            if !doc.star_mode {
                doc.toggle_star_mode();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(arg, "hex") || verb_eq(arg, "hexagon") {
            if doc.star_mode {
                doc.toggle_star_mode();
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "shape.duplicate") || verb_eq(verb, "duplicate") {
        doc.duplicate_selected();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "shape.delete") || verb_eq(verb, "delete") {
        doc.delete_selected();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "shape.front") || verb_eq(verb, "front") {
        doc.bring_to_front();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "shape.back") || verb_eq(verb, "back") {
        doc.send_to_back();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "shape.select") {
        let arg = rest.trim();
        if verb_eq(arg, "none") || verb_eq(arg, "clear") {
            doc.selected = None;
            return SemanticOutcome::Ok;
        }
        let layer_shapes = &doc.frames[doc.current_frame].layers[doc.active_layer];
        if verb_eq(arg, "last") {
            if let Some(sh) = layer_shapes.last() {
                doc.selected = Some(sh.id);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::NotFound;
        }
        if let Ok(idx) = arg.parse::<usize>() {
            if let Some(sh) = layer_shapes.get(idx) {
                doc.selected = Some(sh.id);
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::NotFound;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "cell.clear") {
        doc.clear_active_cell();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "frame.select") || verb_eq(verb, "frame") {
        return apply_playhead_arg(doc, rest);
    }
    if verb_eq(verb, "frame.add") {
        doc.insert_blank_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "frame.duplicate") {
        doc.duplicate_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "frame.delete") {
        doc.delete_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "tween") {
        doc.auto_tween();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "timeline.scroll") || verb_eq(verb, "scroll") {
        return handle_timeline_scroll(doc, rest);
    }

    if verb_eq(verb, "layer.select") || verb_eq(verb, "layer") {
        let Some(li) = parse_layer_arg(rest) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_layer(li);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.visible") {
        let (layer_tok, mode_tok) = parse_command_line(rest);
        let Some(li) = parse_layer_arg(layer_tok) else {
            return SemanticOutcome::Unsupported;
        };
        if mode_tok.is_empty() || verb_eq(mode_tok, "toggle") {
            doc.toggle_layer_visible(li);
            return SemanticOutcome::Ok;
        }
        let Some(on) = parse_bool_arg(mode_tok) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.layers[li].visible != on {
            doc.toggle_layer_visible(li);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "play") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            doc.toggle_play();
            return SemanticOutcome::Ok;
        }
        let Some(on) = parse_bool_arg(arg) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.playing != on {
            doc.toggle_play();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fps") {
        let arg = rest.trim();
        if verb_eq(arg, "inc") {
            let next = match doc.fps {
                0..=8 => 12,
                _ => 24,
            };
            doc.set_fps(next);
            return SemanticOutcome::Ok;
        }
        if verb_eq(arg, "dec") {
            let next = match doc.fps {
                0..=12 => 6,
                _ => 12,
            };
            doc.set_fps(next);
            return SemanticOutcome::Ok;
        }
        let Ok(v) = arg.parse::<u8>() else {
            return SemanticOutcome::Unsupported;
        };
        if !matches!(v, 6 | 12 | 24) {
            return SemanticOutcome::Unsupported;
        }
        doc.set_fps(v);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "loop") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            doc.toggle_loop();
            return SemanticOutcome::Ok;
        }
        let Some(on) = parse_bool_arg(arg) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.loop_playback != on {
            doc.toggle_loop();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "onion") {
        let arg = rest.trim();
        if arg.is_empty() || verb_eq(arg, "toggle") {
            doc.toggle_onion_skin();
            return SemanticOutcome::Ok;
        }
        let Some(on) = parse_bool_arg(arg) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.onion_skin != on {
            doc.toggle_onion_skin();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "redo") {
        doc.redo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.new") {
        doc.new_blank_project();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.demo") {
        doc.load_showcase_animation();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "project.path") {
        let path = parse_kv_arg(rest, "path").unwrap_or_else(|| unquote_arg(rest));
        if path.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(path);
        doc.status = format!("Project path set: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "save") {
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "load") {
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "export") {
        let fmt = parse_kv_arg(rest, "fmt").unwrap_or_else(|| rest.trim());
        if verb_eq(fmt, "gif") {
            if let Err(e) = doc.export_gif_to_fs(fs) {
                doc.status = format!("GIF export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "svg") {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "sheet") || verb_eq(fmt, "png") || verb_eq(fmt, "spritesheet") {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("Spritesheet export failed: {e}");
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        doc.status = format!(
            "AniStudio Commands ({}): tool, draw, move, color, stroke, fill, star_mode, shape.*, cell.clear, frame.*, tween, timeline.scroll, layer.*, play, fps, loop, onion, undo, redo, project.*, save, load, export, help, schema, status",
            COMMANDS.len()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let tree = build_semantic_tree(doc);
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {} nodes ({}B)",
            COMMANDS.len(),
            tree.len(),
            js.len()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "AniStudio {} | {}x{} F{}/{} {}fps {} | tool={} layer={} objs={} onion={} loop={}",
            env!("CARGO_PKG_VERSION"),
            doc.width,
            doc.height,
            doc.current_frame + 1,
            doc.frames.len(),
            doc.fps,
            if doc.playing { "PLAY" } else { "PAUSE" },
            doc.tool.name(),
            doc.layers[doc.active_layer].name,
            doc.total_shapes_in_current_frame(),
            if doc.onion_skin { "on" } else { "off" },
            if doc.loop_playback { "on" } else { "off" }
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (supporting all 8 SemanticAction variants)
/// directly against `AniDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut AniDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                execute_command(doc, fs, raw)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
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
        NID_EXPORT_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("Spritesheet export failed: {e}");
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
        NID_DEL_SHAPE if is_click => {
            doc.delete_selected();
            SemanticOutcome::Ok
        }
        NID_ONION_SKIN => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_onion_skin();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                if let Some(on) = parse_bool_arg(v) {
                    if doc.onion_skin != on {
                        doc.toggle_onion_skin();
                    }
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_AUTO_TWEEN if is_click => {
            doc.auto_tween();
            SemanticOutcome::Ok
        }
        NID_FPS_6 if is_click => {
            doc.set_fps(6);
            SemanticOutcome::Ok
        }
        NID_FPS_12 if is_click => {
            doc.set_fps(12);
            SemanticOutcome::Ok
        }
        NID_FPS_24 if is_click => {
            doc.set_fps(24);
            SemanticOutcome::Ok
        }
        NID_LOOP => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_loop();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                if let Some(on) = parse_bool_arg(v) {
                    if doc.loop_playback != on {
                        doc.toggle_loop();
                    }
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_PAUSE if is_click => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.tool = Tool::from_index((id - NID_TOOL_BASE) as usize);
            doc.status = format!("Tool: {}", doc.tool.name());
            SemanticOutcome::Ok
        }
        NID_FILL_TOGGLE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_fill();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => {
                if let Some(on) = parse_bool_arg(v) {
                    if doc.fill_enabled != on {
                        doc.toggle_fill();
                    }
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + SWATCH_COUNT as u32).contains(&id) && is_click => {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_STROKE_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                apply_stroke_arg(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_DOWN if is_click => {
            doc.adjust_stroke_width(-1.0);
            SemanticOutcome::Ok
        }
        NID_STROKE_UP if is_click => {
            doc.adjust_stroke_width(1.0);
            SemanticOutcome::Ok
        }
        NID_STAR_MODE if is_click => {
            doc.toggle_star_mode();
            SemanticOutcome::Ok
        }
        NID_ADD_SHAPE if is_click => {
            doc.add_quick_shape();
            SemanticOutcome::Ok
        }
        NID_PLAYHEAD_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                apply_playhead_arg(doc, arg)
            }
            SemanticAction::Scroll(arg) => apply_playhead_arg(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DUP_SHAPE if is_click => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_FRONT_SHAPE if is_click => {
            doc.bring_to_front();
            SemanticOutcome::Ok
        }
        NID_BACK_SHAPE if is_click => {
            doc.send_to_back();
            SemanticOutcome::Ok
        }
        NID_RESET_DEMO if is_click => {
            doc.load_showcase_animation();
            SemanticOutcome::Ok
        }
        NID_CLEAR_CELL if is_click => {
            doc.clear_active_cell();
            SemanticOutcome::Ok
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Project path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FIRST_FRAME if is_click => {
            doc.first_frame();
            SemanticOutcome::Ok
        }
        NID_PREV_FRAME if is_click => {
            doc.prev_frame();
            SemanticOutcome::Ok
        }
        NID_NEXT_FRAME if is_click => {
            doc.next_frame();
            SemanticOutcome::Ok
        }
        NID_LAST_FRAME if is_click => {
            doc.last_frame();
            SemanticOutcome::Ok
        }
        NID_ADD_BLANK_FRAME if is_click => {
            doc.insert_blank_frame();
            SemanticOutcome::Ok
        }
        NID_DUP_FRAME if is_click => {
            doc.duplicate_frame();
            SemanticOutcome::Ok
        }
        NID_DEL_FRAME if is_click => {
            doc.delete_frame();
            SemanticOutcome::Ok
        }
        NID_TIMELINE_PREV_PAGE if is_click => {
            doc.scroll_timeline(-4);
            SemanticOutcome::Ok
        }
        NID_TIMELINE_NEXT_PAGE if is_click => {
            doc.scroll_timeline(4);
            SemanticOutcome::Ok
        }
        NID_LAYERS_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                let next = if verb_eq(s, "up") || verb_eq(s, "prev") {
                    doc.active_layer.saturating_sub(1)
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    (doc.active_layer + 1).min(LAYER_COUNT - 1)
                } else if let Some(v) =
                    parse_adjust_delta(s, doc.active_layer as i32, 1, 0, (LAYER_COUNT - 1) as i32)
                {
                    v.max(0) as usize
                } else {
                    return SemanticOutcome::Unsupported;
                };
                doc.select_layer(next);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_timeline_scroll(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_visible((id - NID_LAYER_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_FRAME_CELL_BASE..NID_FRAME_CELL_BASE + MAX_TIMELINE_COLS as u32).contains(&id)
            && is_click =>
        {
            let col = (id - NID_FRAME_CELL_BASE) as usize;
            let fidx = doc.timeline_scroll + col;
            if fidx < doc.frames.len() {
                doc.select_frame(fidx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_STAGE => match action {
            SemanticAction::Command(raw) => execute_command(doc, fs, raw),
            SemanticAction::Invoke => {
                doc.add_quick_shape();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                apply_playhead_arg(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ if matches!(action, SemanticAction::Focus) => {
            if build_semantic_tree(doc).find(node_id).is_some() {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
