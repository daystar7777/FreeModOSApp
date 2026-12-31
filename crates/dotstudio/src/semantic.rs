//! DotStudio Pro — OS-Native Semantic Control v3 tree builder, `NID_APP_CTL`
//! command dispatcher, declarative JSON schema, and `OP_SEMANTIC_ACT` router.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS
//! (`x86_64-unknown-none`, `no_std + alloc`, `#![deny(clippy::float_arithmetic)]`).

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, LogActor,
    Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE,
    CAP_SCROLL, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{now_ms, DotDocument, MAX_TIMELINE_COLS, MAX_ZOOM, MIN_ZOOM};
use crate::layout::{self, STATUS_RECT, VIEWPORT_RECT};
use crate::model::{
    parse_hex_argb, DitherPattern, FocusField, ShadeMode, Tool, CANVAS_PRESETS, LAYER_COUNT,
    PALETTE_SLOTS,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_GIF: u32 = 13;
pub const NID_EXPORT_SHEET: u32 = 14;
pub const NID_EXPORT_ATLAS: u32 = 15;
pub const NID_EXPORT_GPL: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_SYM_X: u32 = 19;
pub const NID_SYM_Y: u32 = 20;
pub const NID_TILE_PREVIEW: u32 = 21;
pub const NID_ONION_SKIN: u32 = 22;
pub const NID_GRID: u32 = 23;
pub const NID_ZOOM_OUT: u32 = 24;
pub const NID_ZOOM_IN: u32 = 25;
pub const NID_FPS_8: u32 = 26;
pub const NID_FPS_12: u32 = 27;
pub const NID_PLAY_PAUSE: u32 = 28;
pub const NID_FPS_SLIDER: u32 = 29;

pub const NID_TOOL_BASE: u32 = 30; // 30..=38 (9 tools)
pub const NID_PIXEL_PERFECT: u32 = 39;
pub const NID_FILL_SHAPES: u32 = 40;
pub const NID_TOOL_MODE: u32 = 41;
pub const NID_SWAP_FG_BG: u32 = 42;
pub const NID_SWATCH_BASE: u32 = 44; // 44..=59 (16 swatches)
pub const NID_IMPORT_PAL: u32 = 60;
pub const NID_EXPORT_HEX: u32 = 61;
pub const NID_EXPORT_PAL: u32 = 62;
pub const NID_ZOOM_SLIDER: u32 = 63;

pub const NID_SIZE_BASE: u32 = 64; // 64..=67 (16, 32, 48, 64)
pub const NID_FLIP_H: u32 = 68;
pub const NID_FLIP_V: u32 = 69;
pub const NID_CLEAR_LAYER: u32 = 70;
pub const NID_RELOAD_DEMO: u32 = 71;
pub const NID_LOOP: u32 = 72;
pub const NID_PATH_INPUT: u32 = 73;

pub const NID_FIRST_FRAME: u32 = 74;
pub const NID_PREV_FRAME: u32 = 75;
pub const NID_NEXT_FRAME: u32 = 76;
pub const NID_LAST_FRAME: u32 = 77;
pub const NID_ADD_BLANK_FRAME: u32 = 78;
pub const NID_DUP_FRAME: u32 = 79;
pub const NID_DEL_FRAME: u32 = 80;

pub const NID_LAYER_VIS_BASE: u32 = 82; // 82..=84
pub const NID_LAYER_SEL_BASE: u32 = 86; // 86..=88
pub const NID_FRAME_CELL_BASE: u32 = 90; // 90..=101 (up to 12 visible cells)

pub const NID_TIMELINE_PREV: u32 = 105;
pub const NID_TIMELINE_NEXT: u32 = 106;
pub const NID_TIMELINE_AREA: u32 = 107;
pub const NID_LAYERS_LIST: u32 = 108;
pub const NID_LAYER_LOCK_BASE: u32 = 110; // 110..=112

pub const NID_CANVAS: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Complete declarative Semantic Control v3 command catalog on `NID_APP_CTL`.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<pencil|eraser|fill|picker|line|rect|ellipse|dither|shade>",
        summary: "Select active pixel-art drawing tool",
    },
    CommandSpec {
        verb: "draw",
        args: "<px|erase|line|rect|ellipse|fill|dither|shade|lighten|darken ...>",
        summary: "Execute direct pixel drawing script on active layer",
    },
    CommandSpec {
        verb: "color",
        args: "<#RRGGBB>",
        summary: "Set primary foreground RGB hex color",
    },
    CommandSpec {
        verb: "swatch",
        args: "<0..15> [bg]",
        summary: "Select primary or secondary palette swatch",
    },
    CommandSpec {
        verb: "swap_colors",
        args: "",
        summary: "Swap primary and secondary colors",
    },
    CommandSpec {
        verb: "palette.cycle",
        args: "",
        summary: "Cycle built-in 16-color pixel art ramp",
    },
    CommandSpec {
        verb: "palette.import",
        args: "[TEXT]",
        summary: "Import .gpl/.pal/.hex palette text or load from FS",
    },
    CommandSpec {
        verb: "canvas.size",
        args: "<16|32|48|64|WxH>",
        summary: "Resize sprite canvas dimensions",
    },
    CommandSpec {
        verb: "canvas.new",
        args: "",
        summary: "Create a new blank sprite project",
    },
    CommandSpec {
        verb: "canvas.demo",
        args: "",
        summary: "Reload 8-frame 32x32 Knight showcase",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|in|out|min|max>",
        summary: "Adjust pixel canvas zoom (4..16x)",
    },
    CommandSpec {
        verb: "sym",
        args: "<x|y|xy|off> [on|off|toggle]",
        summary: "Configure horizontal and vertical symmetry",
    },
    CommandSpec {
        verb: "tile",
        args: "<on|off|toggle>",
        summary: "Toggle 3x3 seamless tilemap preview",
    },
    CommandSpec {
        verb: "onion",
        args: "<on|off|toggle>",
        summary: "Toggle animation onion skinning",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle pixel grid overlay",
    },
    CommandSpec {
        verb: "pixel_perfect",
        args: "<on|off|toggle>",
        summary: "Toggle pixel-perfect pencil pruning",
    },
    CommandSpec {
        verb: "fill_shapes",
        args: "<on|off|toggle>",
        summary: "Toggle filled vs outline rect/ellipse shapes",
    },
    CommandSpec {
        verb: "tool_mode",
        args: "<next|chk50|bay25|bay75|light|dark>",
        summary: "Set or cycle dither pattern / shading mode",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<0..2|shadow|character|weapon>",
        summary: "Select active sprite layer",
    },
    CommandSpec {
        verb: "layer.visible",
        args: "<0..2> [on|off|toggle]",
        summary: "Set or toggle layer visibility",
    },
    CommandSpec {
        verb: "layer.lock",
        args: "<0..2> [on|off|toggle]",
        summary: "Set or toggle layer edit lock",
    },
    CommandSpec {
        verb: "layer.flip",
        args: "<h|v>",
        summary: "Flip active layer horizontally or vertically",
    },
    CommandSpec {
        verb: "layer.clear",
        args: "",
        summary: "Clear pixels on active layer of current frame",
    },
    CommandSpec {
        verb: "frame.select",
        args: "<1..N|first|prev|next|last>",
        summary: "Jump playhead to target animation frame",
    },
    CommandSpec {
        verb: "frame.add",
        args: "[blank|dup]",
        summary: "Insert blank frame or duplicate current frame",
    },
    CommandSpec {
        verb: "frame.delete",
        args: "",
        summary: "Delete current animation frame",
    },
    CommandSpec {
        verb: "timeline.scroll",
        args: "<left|right|start|end|+N|-N>",
        summary: "Scroll visible timeline frame columns",
    },
    CommandSpec {
        verb: "play",
        args: "[on|off|toggle]",
        summary: "Play, pause, or toggle sprite animation",
    },
    CommandSpec {
        verb: "fps",
        args: "<+N|-N|=N|1..24>",
        summary: "Adjust animation playback FPS (1..24)",
    },
    CommandSpec {
        verb: "loop",
        args: "<on|off|toggle>",
        summary: "Toggle looping playback",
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
        verb: "path",
        args: "<PATH>",
        summary: "Set project .dot.json file path",
    },
    CommandSpec {
        verb: "save",
        args: "[PATH]",
        summary: "Save lossless .dot.json project",
    },
    CommandSpec {
        verb: "load",
        args: "[PATH]",
        summary: "Load .dot.json project from filesystem",
    },
    CommandSpec {
        verb: "export",
        args: "<gif|sheet|atlas|gpl|hex|pal>",
        summary: "Export GIF89a, PNG sheet, JSON atlas, or palette",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 JSON schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full sprite studio status summary",
    },
];

pub fn visible_timeline_cols(doc: &DotDocument) -> usize {
    doc.frames
        .len()
        .saturating_sub(doc.timeline_scroll)
        .min(MAX_TIMELINE_COLS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DotStudio.
pub fn schema_json(doc: &DotDocument) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("dotstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`<= MAX_NODES`) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &DotDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command)
    let ctl_summary = format!(
        "{}x{} {}x | F{}/{} {}fps | L:{} | {} | {}",
        doc.width,
        doc.height,
        doc.zoom,
        doc.current_frame + 1,
        doc.frames.len(),
        doc.fps,
        doc.layers[doc.active_layer].name,
        doc.tool.name(),
        if doc.playing { "PLAY" } else { "PAUSED" },
    );
    tree.app_control(layout::app_control_rect(), "DotStudio Control", &ctl_summary);

    // 1. Top Toolbar (19 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank Sprite", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.dot.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.dot.json)", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animated GIF89a", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Spritesheet", true, false);
    tree.button(NID_EXPORT_ATLAS, layout::export_atlas_rect(), "Export JSON Sprite Atlas", true, false);
    tree.button(NID_EXPORT_GPL, layout::export_gpl_rect(), "Export Palette (.gpl)", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    tree.checkbox(NID_SYM_X, layout::sym_x_rect(), "Horizontal Symmetry (X)", doc.sym_x, true);
    tree.checkbox(NID_SYM_Y, layout::sym_y_rect(), "Vertical Symmetry (Y)", doc.sym_y, true);
    tree.checkbox(
        NID_TILE_PREVIEW,
        layout::tile_rect(),
        "3x3 Seamless Tilemap Preview (T)",
        doc.tile_preview,
        true,
    );
    tree.checkbox(NID_ONION_SKIN, layout::onion_rect(), "Onion Skinning (N)", doc.onion_skin, true);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Pixel Grid Overlay", doc.grid_visible, true);

    let zoom_out_st = ST_VISIBLE
        | ST_INTERACTIVE
        | CAP_INVOKE
        | CAP_ADJUST
        | if doc.zoom > MIN_ZOOM { ST_ENABLED } else { 0 };
    tree.push(NID_ZOOM_OUT, Role::Button, zoom_out_st, layout::zoom_out_rect(), "Zoom Out (-)", "");

    let zoom_in_st = ST_VISIBLE
        | ST_INTERACTIVE
        | CAP_INVOKE
        | CAP_ADJUST
        | if doc.zoom < MAX_ZOOM { ST_ENABLED } else { 0 };
    tree.push(NID_ZOOM_IN, Role::Button, zoom_in_st, layout::zoom_in_rect(), "Zoom In (+)", "");

    tree.button(NID_FPS_8, layout::fps8_rect(), "8 FPS", true, doc.fps == 8);
    tree.button(NID_FPS_12, layout::fps12_rect(), "12 FPS", true, doc.fps == 12);

    let play_lbl = if doc.playing {
        "Pause Animation (Space)"
    } else {
        "Play Animation (Space)"
    };
    let play_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_INVOKE
        | CAP_TOGGLE
        | if doc.playing { ST_SELECTED } else { 0 };
    tree.push(
        NID_PLAY_PAUSE,
        Role::Button,
        play_st,
        layout::play_rect(),
        play_lbl,
        if doc.playing { "Playing" } else { "Paused" },
    );

    // 2. Left Tool & Palette Rail (32 interactive controls)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(
            NID_TOOL_BASE + i as u32,
            layout::tool_rect(i),
            &lbl,
            true,
            doc.tool == tool,
        );
    }
    tree.checkbox(
        NID_PIXEL_PERFECT,
        layout::pixel_perfect_rect(),
        "Pixel-Perfect Pencil (P)",
        doc.pixel_perfect,
        true,
    );
    tree.checkbox(
        NID_FILL_SHAPES,
        layout::fill_shapes_rect(),
        "Fill Rect/Ellipse Shapes",
        doc.fill_shapes,
        true,
    );
    let mode_lbl = if doc.tool == Tool::Shading {
        format!("Shade Mode: {}", doc.shade_mode.label())
    } else {
        format!("Dither Mode: {}", doc.dither_pattern.label())
    };
    tree.button(NID_TOOL_MODE, layout::tool_mode_rect(), &mode_lbl, true, false);
    tree.button(
        NID_SWAP_FG_BG,
        layout::swap_fg_bg_rect(),
        "Swap Primary/Secondary Color",
        true,
        false,
    );

    let swatch_n = doc.palette.len().min(PALETTE_SLOTS);
    for i in 0..swatch_n {
        let c = &doc.palette[i];
        let lbl = format!("Swatch {}: {} (#{})", i + 1, c.name, c.hex_string());
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.fg_idx == i,
        );
    }
    tree.push(
        NID_IMPORT_PAL,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SET_VALUE,
        layout::import_pal_rect(),
        "Import/Cycle Palette (.gpl/.pal/.hex)",
        "",
    );
    tree.button(NID_EXPORT_HEX, layout::export_hex_rect(), "Export Palette (.hex)", true, false);
    tree.button(NID_EXPORT_PAL, layout::export_pal_rect(), "Export Palette (.pal)", true, false);

    // 3. Right Inspector (12 interactive controls including Zoom & FPS Sliders)
    let zoom_val = format!("{}x", doc.zoom);
    tree.slider(
        NID_ZOOM_SLIDER,
        layout::zoom_slider_rect(),
        "Canvas Zoom",
        &zoom_val,
        true,
        false,
    );
    let fps_val = format!("{} FPS", doc.fps);
    tree.slider(
        NID_FPS_SLIDER,
        layout::fps_slider_rect(),
        "Animation FPS",
        &fps_val,
        true,
        false,
    );

    for (i, &dim) in CANVAS_PRESETS.iter().enumerate() {
        let lbl = format!("Canvas Size {}x{}", dim, dim);
        tree.button(
            NID_SIZE_BASE + i as u32,
            layout::size_preset_rect(i),
            &lbl,
            true,
            doc.width == dim && doc.height == dim,
        );
    }
    tree.button(NID_FLIP_H, layout::flip_h_rect(), "Flip Layer Horizontal", true, false);
    tree.button(NID_FLIP_V, layout::flip_v_rect(), "Flip Layer Vertical", true, false);
    tree.button(NID_CLEAR_LAYER, layout::clear_layer_rect(), "Clear Active Layer", true, false);
    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Knight 8f Showcase", true, false);
    tree.checkbox(NID_LOOP, layout::loop_rect(), "Loop Playback", doc.loop_playback, true);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Multi-Layer Timeline (containers + hierarchical parent_id links)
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
    tree.button(NID_DUP_FRAME, layout::dup_frame_rect(), "Duplicate Frame", true, false);
    tree.button(NID_DEL_FRAME, layout::del_frame_rect(), "Delete Frame", doc.frames.len() > 1, false);

    let vis_cols = visible_timeline_cols(doc);
    let prev_page_st = ST_VISIBLE
        | ST_INTERACTIVE
        | CAP_INVOKE
        | CAP_SCROLL
        | if doc.timeline_scroll > 0 { ST_ENABLED } else { 0 };
    tree.push(
        NID_TIMELINE_PREV,
        Role::Button,
        prev_page_st,
        layout::timeline_prev_page_rect(),
        "Timeline Previous Page",
        "",
    );
    let next_page_st = ST_VISIBLE
        | ST_INTERACTIVE
        | CAP_INVOKE
        | CAP_SCROLL
        | if doc.timeline_scroll + vis_cols < doc.frames.len() {
            ST_ENABLED
        } else {
            0
        };
    tree.push(
        NID_TIMELINE_NEXT,
        Role::Button,
        next_page_st,
        layout::timeline_next_page_rect(),
        "Timeline Next Page",
        "",
    );

    let layers_val = format!("{} layers (active: {})", LAYER_COUNT, doc.layers[doc.active_layer].name);
    tree.list(NID_LAYERS_LIST, layout::layers_list_rect(), "Sprite Layers", &layers_val);
    for li in 0..LAYER_COUNT {
        let lm = &doc.layers[li];
        let vis_lbl = format!("Toggle Layer Visibility: {}", lm.name);
        let vis_st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_TOGGLE
            | if lm.visible { ST_CHECKED } else { 0 };
        tree.push_child(
            NID_LAYER_VIS_BASE + li as u32,
            NID_LAYERS_LIST,
            Role::Checkbox,
            vis_st,
            layout::layer_vis_rect(li),
            &vis_lbl,
            "",
        );

        let lock_lbl = format!("Lock Layer: {}", lm.name);
        let lock_st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_TOGGLE
            | if lm.locked { ST_CHECKED } else { 0 };
        tree.push_child(
            NID_LAYER_LOCK_BASE + li as u32,
            NID_LAYERS_LIST,
            Role::Checkbox,
            lock_st,
            layout::layer_lock_rect(li),
            &lock_lbl,
            "",
        );

        let px_cnt = doc.frames[doc.current_frame].layers[li].non_empty_count();
        let val = format!(
            "{px_cnt}px{}{}",
            if lm.visible { "" } else { " (hidden)" },
            if lm.locked { " [locked]" } else { "" }
        );
        tree.list_item_in(
            NID_LAYER_SEL_BASE + li as u32,
            NID_LAYERS_LIST,
            layout::layer_select_rect(li),
            &lm.name,
            &val,
            doc.active_layer == li,
        );
    }

    let tl_val = format!(
        "Frames {}-{} of {}",
        doc.timeline_scroll + 1,
        (doc.timeline_scroll + vis_cols).min(doc.frames.len()),
        doc.frames.len()
    );
    tree.scrollarea(NID_TIMELINE_AREA, layout::timeline_area_rect(), "Animation Timeline", &tl_val);
    for col in 0..vis_cols {
        let fidx = doc.timeline_scroll + col;
        let lbl = format!("Frame {}", fidx + 1);
        let px_cnt = doc.frames[fidx].layers[doc.active_layer].non_empty_count();
        let val = format!("{px_cnt}px");
        tree.list_item_in(
            NID_FRAME_CELL_BASE + col as u32,
            NID_TIMELINE_AREA,
            layout::frame_cell_rect(doc.active_layer, col),
            &lbl,
            &val,
            doc.current_frame == fidx,
        );
    }

    // 5. Center Pixel Canvas (`Role::Canvas`) & Status Bar
    let canvas_val = format!(
        "{}x{} {}x | F{}/{} {}fps | L:{} | T:{} | Onion:{} | Sym:{}{} | Tile:{}",
        doc.width,
        doc.height,
        doc.zoom,
        doc.current_frame + 1,
        doc.frames.len(),
        doc.fps,
        doc.layers[doc.active_layer].name,
        doc.tool.name(),
        if doc.onion_skin { "ON" } else { "OFF" },
        if doc.sym_x { "X" } else { "-" },
        if doc.sym_y { "Y" } else { "-" },
        if doc.tile_preview { "3x3" } else { "1x1" },
    );
    let canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_INVOKE
        | if doc.focus == FocusField::None {
            ST_FOCUSED
        } else {
            0
        };
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        VIEWPORT_RECT,
        "Pixel Art Canvas",
        &canvas_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_bool_mode(arg: &str) -> Option<Option<bool>> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(None)
    } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
        Some(Some(true))
    } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
        Some(Some(false))
    } else {
        None
    }
}

fn parse_layer_idx(tok: &str) -> Option<usize> {
    let s = tok.trim();
    if let Ok(n) = s.parse::<usize>() {
        return (n < LAYER_COUNT).then_some(n);
    }
    if verb_eq(s, "shadow") {
        Some(0)
    } else if verb_eq(s, "character") || verb_eq(s, "char") {
        Some(1)
    } else if verb_eq(s, "weapon") || verb_eq(s, "fx") || verb_eq(s, "weapon/fx") {
        Some(2)
    } else {
        None
    }
}

fn handle_zoom_arg(doc: &mut DotDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "in") {
        doc.adjust_zoom(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        doc.adjust_zoom(-1);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('x').or_else(|| s.strip_suffix('X')).unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, doc.zoom, 1, MIN_ZOOM, MAX_ZOOM) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_zoom(next);
    SemanticOutcome::Ok
}

fn handle_fps_arg(doc: &mut DotDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let clean = s
        .strip_suffix("fps")
        .or_else(|| s.strip_suffix("FPS"))
        .unwrap_or(s)
        .trim();
    let Some(next) = parse_adjust_delta(clean, doc.fps as i32, 2, 1, 24) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_fps(next as u16);
    SemanticOutcome::Ok
}

fn handle_timeline_scroll(doc: &mut DotDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.frames.len().saturating_sub(MAX_TIMELINE_COLS);
    if verb_eq(s, "left") || verb_eq(s, "up") {
        doc.scroll_timeline(-1);
    } else if verb_eq(s, "right") || verb_eq(s, "down") {
        doc.scroll_timeline(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") || verb_eq(s, "prev") {
        doc.scroll_timeline(-4);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") || verb_eq(s, "next") {
        doc.scroll_timeline(4);
    } else if verb_eq(s, "start") || verb_eq(s, "top") || verb_eq(s, "home") {
        doc.timeline_scroll = 0;
    } else if verb_eq(s, "end") || verb_eq(s, "bottom") {
        doc.timeline_scroll = max_scroll;
    } else if let Some(next) =
        parse_adjust_delta(s, doc.timeline_scroll as i32, 1, 0, max_scroll as i32)
    {
        doc.timeline_scroll = next.max(0) as usize;
        doc.clamp_timeline_scroll();
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Timeline scroll {}/{}", doc.timeline_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(doc: &mut DotDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") || verb_eq(s, "in") || verb_eq(s, "zoom_in") {
        doc.adjust_zoom(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") || verb_eq(s, "out") || verb_eq(s, "zoom_out") {
        doc.adjust_zoom(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") || verb_eq(s, "prev") {
        doc.prev_frame();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "next") {
        doc.next_frame();
        return SemanticOutcome::Ok;
    }
    handle_zoom_arg(doc, s)
}

/// Execute a Semantic Control v3 command string against `DotDocument` and `FsBackend`.
pub fn execute_command(
    doc: &mut DotDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let ts = now_ms();

    if verb_eq(verb, "tool") {
        let (tok, _) = parse_command_line(args);
        let Some(tool) = Tool::from_name(tok) else {
            return SemanticOutcome::Unsupported;
        };
        doc.tool = tool;
        doc.focus = FocusField::None;
        doc.status = format!("Tool: {} ({})", doc.tool.name(), doc.tool.shortcut());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.tool", doc.tool.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draw") {
        return match doc.exec_canvas_command(args) {
            Ok(ops) => {
                doc.sem_log
                    .log_cmd(ts, LogActor::Agent, 0, "cmd.draw", "canvas", &format!("{ops} ops"));
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Canvas cmd error: {e}");
                doc.sem_log.log_error(ts, NID_CANVAS, "cmd.draw", "canvas", &e);
                SemanticOutcome::Unsupported
            }
        };
    }

    // Direct canvas primitives on NID_APP_CTL too (`px`, `erase`, `line`, `rect`, `ellipse`, `fill`, `dither`, `shade`, `lighten`, `darken`)
    if matches!(
        verb.to_ascii_lowercase().as_str(),
        "px" | "pixel" | "dot" | "erase" | "line" | "rect" | "ellipse" | "oval" | "fill" | "dither"
            | "shade" | "lighten" | "darken"
    ) {
        return match doc.exec_canvas_command(raw) {
            Ok(ops) => {
                doc.sem_log
                    .log_cmd(ts, LogActor::Agent, 0, "cmd.draw", verb, &format!("{ops} ops"));
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Canvas cmd error: {e}");
                doc.sem_log.log_error(ts, NID_CANVAS, "cmd.draw", verb, &e);
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "color") {
        let (tok, _) = parse_command_line(args);
        let Some(col) = parse_hex_argb(tok) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_fg_argb(col);
        doc.status = format!("Primary color set to {}", tok);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.color", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "swatch") {
        let (idx_tok, rest) = parse_command_line(args);
        let Ok(idx) = idx_tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= doc.palette.len() {
            return SemanticOutcome::Unsupported;
        }
        let (target_tok, _) = parse_command_line(rest);
        if verb_eq(target_tok, "bg") || verb_eq(target_tok, "secondary") {
            doc.set_bg_swatch(idx);
        } else if target_tok.is_empty() || verb_eq(target_tok, "fg") || verb_eq(target_tok, "primary") {
            doc.set_swatch(idx);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.swatch", &format!("#{idx}"), &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "swap_colors") {
        doc.swap_fg_bg();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.swap_colors", "palette", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "palette.cycle") {
        doc.cycle_builtin_palette();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.palette", "cycle", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "palette.import") {
        let trimmed = args.trim();
        if trimmed.is_empty() {
            doc.import_palette_from_fs_or_cycle(fs);
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "cmd.palette", "import_fs", &doc.status.clone());
            return SemanticOutcome::Ok;
        }
        let normalized = trimmed.replace("\\n", "\n");
        return match doc.import_palette_text(&normalized) {
            Ok(cnt) => {
                doc.sem_log.log_cmd(
                    ts,
                    LogActor::Agent,
                    0,
                    "cmd.palette",
                    "import",
                    &format!("{cnt} colors"),
                );
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Palette import failed: {e}");
                doc.sem_log.log_error(ts, NID_IMPORT_PAL, "cmd.palette", "import", &e);
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "canvas.size") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let (w, h) = if let Some((ws, hs)) = tok.split_once('x').or_else(|| tok.split_once('X')) {
            let (Ok(w), Ok(h)) = (ws.parse::<u32>(), hs.parse::<u32>()) else {
                return SemanticOutcome::Unsupported;
            };
            (w, h)
        } else {
            let Ok(dim) = tok.parse::<u32>() else {
                return SemanticOutcome::Unsupported;
            };
            (dim, dim)
        };
        if !(8..=64).contains(&w) || !(8..=64).contains(&h) {
            return SemanticOutcome::Unsupported;
        }
        doc.resize_canvas(w, h);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.canvas", "size", &format!("{w}x{h}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "canvas.new") {
        doc.new_blank_project();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.canvas", "new", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "canvas.demo") {
        doc.reload_showcase();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.canvas", "demo", "knight_8f");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        let res = handle_zoom_arg(doc, args);
        if res == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "cmd.zoom", "canvas", &format!("{}x", doc.zoom));
        }
        return res;
    }

    if verb_eq(verb, "sym") {
        let (axis, rest) = parse_command_line(args);
        if axis.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(axis, "off") || verb_eq(axis, "none") {
            doc.sym_x = false;
            doc.sym_y = false;
            doc.status = String::from("Symmetry: OFF");
        } else if verb_eq(axis, "x") {
            let Some(mode) = parse_bool_mode(rest) else {
                return SemanticOutcome::Unsupported;
            };
            match mode {
                None => doc.toggle_sym_x(),
                Some(v) => {
                    doc.sym_x = v;
                    doc.status = format!("Horizontal Symmetry X: {}", if v { "ON" } else { "OFF" });
                }
            }
        } else if verb_eq(axis, "y") {
            let Some(mode) = parse_bool_mode(rest) else {
                return SemanticOutcome::Unsupported;
            };
            match mode {
                None => doc.toggle_sym_y(),
                Some(v) => {
                    doc.sym_y = v;
                    doc.status = format!("Vertical Symmetry Y: {}", if v { "ON" } else { "OFF" });
                }
            }
        } else if verb_eq(axis, "xy") || verb_eq(axis, "both") {
            let Some(mode) = parse_bool_mode(rest) else {
                return SemanticOutcome::Unsupported;
            };
            let v = mode.unwrap_or(!(doc.sym_x && doc.sym_y));
            doc.sym_x = v;
            doc.sym_y = v;
            doc.status = format!("4-Way Symmetry XY: {}", if v { "ON" } else { "OFF" });
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.sym", axis, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tile") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_tile_preview(),
            Some(v) => {
                doc.tile_preview = v;
                doc.status = format!("3x3 Seamless Tilemap Preview: {}", if v { "ON" } else { "OFF" });
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.tile",
            "tile_preview",
            if doc.tile_preview { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "onion") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_onion_skin(),
            Some(v) => {
                doc.onion_skin = v;
                doc.status = format!("Onion Skin: {}", if v { "ON" } else { "OFF" });
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.onion",
            "onion_skin",
            if doc.onion_skin { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_grid(),
            Some(v) => {
                doc.grid_visible = v;
                doc.status = format!("Pixel Grid: {}", if v { "ON" } else { "OFF" });
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.grid",
            "grid",
            if doc.grid_visible { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pixel_perfect") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_pixel_perfect(),
            Some(v) => {
                doc.pixel_perfect = v;
                doc.status = format!("Pixel-Perfect Pencil: {}", if v { "ON" } else { "OFF" });
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.pixel_perfect",
            "pencil",
            if doc.pixel_perfect { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fill_shapes") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_fill_shapes(),
            Some(v) => {
                doc.fill_shapes = v;
                doc.status = format!("Shape Fill: {}", if v { "Filled" } else { "Outline" });
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.fill_shapes",
            "shapes",
            if doc.fill_shapes { "filled" } else { "outline" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool_mode") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "next") {
            doc.cycle_tool_mode();
        } else if verb_eq(tok, "chk50") || verb_eq(tok, "checker") {
            doc.dither_pattern = DitherPattern::Checker50;
            doc.status = String::from("Dither Pattern: Chk50");
        } else if verb_eq(tok, "bay25") {
            doc.dither_pattern = DitherPattern::Bayer25;
            doc.status = String::from("Dither Pattern: Bay25");
        } else if verb_eq(tok, "bay75") {
            doc.dither_pattern = DitherPattern::Bayer75;
            doc.status = String::from("Dither Pattern: Bay75");
        } else if verb_eq(tok, "light") || verb_eq(tok, "lighten") {
            doc.shade_mode = ShadeMode::Lighten;
            doc.status = String::from("Shading Mode: Light");
        } else if verb_eq(tok, "dark") || verb_eq(tok, "darken") {
            doc.shade_mode = ShadeMode::Darken;
            doc.status = String::from("Shading Mode: Dark");
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.tool_mode", tok, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.select") {
        let (tok, _) = parse_command_line(args);
        let Some(li) = parse_layer_idx(tok) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_layer(li);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.layer",
            &doc.layers[li].name.clone(),
            "select",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.visible") {
        let (tok, rest) = parse_command_line(args);
        let Some(li) = parse_layer_idx(tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(mode) = parse_bool_mode(rest) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_layer_visible(li),
            Some(v) => {
                doc.layers[li].visible = v;
                doc.status = format!(
                    "Layer '{}': {}",
                    doc.layers[li].name,
                    if v { "Visible" } else { "Hidden" }
                );
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.layer.vis",
            &doc.layers[li].name.clone(),
            if doc.layers[li].visible { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.lock") {
        let (tok, rest) = parse_command_line(args);
        let Some(li) = parse_layer_idx(tok) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(mode) = parse_bool_mode(rest) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_layer_locked(li),
            Some(v) => {
                doc.layers[li].locked = v;
                doc.status = format!(
                    "Layer '{}': {}",
                    doc.layers[li].name,
                    if v { "Locked" } else { "Unlocked" }
                );
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.layer.lock",
            &doc.layers[li].name.clone(),
            if doc.layers[li].locked { "locked" } else { "unlocked" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.flip") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "h") || verb_eq(tok, "horizontal") {
            doc.flip_active_layer_h();
        } else if verb_eq(tok, "v") || verb_eq(tok, "vertical") {
            doc.flip_active_layer_v();
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.layer.flip", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.clear") {
        doc.clear_active_layer();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.layer.clear",
            &doc.layers[doc.active_layer].name.clone(),
            "cleared",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "frame.select") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(tok, "first") {
            doc.first_frame();
        } else if verb_eq(tok, "prev") {
            doc.prev_frame();
        } else if verb_eq(tok, "next") {
            doc.next_frame();
        } else if verb_eq(tok, "last") {
            doc.last_frame();
        } else if let Ok(one_based) = tok.parse::<usize>() {
            if one_based == 0 || one_based > doc.frames.len() {
                return SemanticOutcome::Unsupported;
            }
            doc.select_frame(one_based - 1);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.frame",
            "select",
            &format!("F{}/{}", doc.current_frame + 1, doc.frames.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "frame.add") {
        let (tok, _) = parse_command_line(args);
        let ok = if tok.is_empty() || verb_eq(tok, "blank") {
            doc.insert_blank_frame()
        } else if verb_eq(tok, "dup") || verb_eq(tok, "duplicate") {
            doc.duplicate_frame()
        } else {
            return SemanticOutcome::Unsupported;
        };
        if ok {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "cmd.frame.add",
                if tok.is_empty() { "blank" } else { tok },
                &format!("{} frames", doc.frames.len()),
            );
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "frame.delete") {
        doc.delete_frame();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.frame.del",
            "timeline",
            &format!("{} frames", doc.frames.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "timeline.scroll") {
        let res = handle_timeline_scroll(doc, args);
        if res == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "cmd.timeline",
                "scroll",
                &format!("offset={}", doc.timeline_scroll),
            );
        }
        return res;
    }

    if verb_eq(verb, "play") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_play(),
            Some(v) => {
                doc.playing = v;
                doc.status = if v {
                    format!("Playing ({} FPS)", doc.fps)
                } else {
                    format!("Paused on Frame {}/{}", doc.current_frame + 1, doc.frames.len())
                };
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.play",
            "transport",
            if doc.playing { "playing" } else { "paused" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "fps") {
        let res = handle_fps_arg(doc, args);
        if res == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "cmd.fps", "transport", &format!("{}fps", doc.fps));
        }
        return res;
    }

    if verb_eq(verb, "loop") {
        let Some(mode) = parse_bool_mode(args) else {
            return SemanticOutcome::Unsupported;
        };
        match mode {
            None => doc.toggle_loop(),
            Some(v) => {
                doc.loop_playback = v;
                doc.status = format!("Loop Playback: {}", if v { "ON" } else { "OFF" });
            }
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.loop",
            "transport",
            if doc.loop_playback { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.undo", "history", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.redo", "history", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = args.trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Project path set: {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.path", p, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = args.trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.save", &doc.file_path.clone(), &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        let p = args.trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.load", &doc.file_path.clone(), &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (fmt, _) = parse_command_line(args);
        let res = if verb_eq(fmt, "gif") {
            doc.export_gif_to_fs(fs)
        } else if verb_eq(fmt, "sheet") || verb_eq(fmt, "png") || verb_eq(fmt, "spritesheet") {
            doc.export_spritesheet_to_fs(fs)
        } else if verb_eq(fmt, "atlas") || verb_eq(fmt, "json") {
            doc.export_atlas_to_fs(fs)
        } else if verb_eq(fmt, "gpl") {
            doc.export_gpl_to_fs(fs)
        } else if verb_eq(fmt, "hex") {
            doc.export_hex_to_fs(fs)
        } else if verb_eq(fmt, "pal") {
            doc.export_jasc_pal_to_fs(fs)
        } else {
            return SemanticOutcome::Unsupported;
        };
        if let Err(e) = res {
            doc.status = format!("Export {fmt} failed: {e}");
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.export", fmt, &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: tool draw color swatch palette.* canvas.* zoom sym tile onion grid layer.* frame.* timeline.scroll play fps save load export",
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "cmd.help", "dotstudio", "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "cmd.schema",
            "dotstudio",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{}x{} {}x | F{}/{} {}fps | L:{} | T:{} | Onion:{} | Sym:{}{} | Tile:{} | {}",
            doc.width,
            doc.height,
            doc.zoom,
            doc.current_frame + 1,
            doc.frames.len(),
            doc.fps,
            doc.layers[doc.active_layer].name,
            doc.tool.name(),
            if doc.onion_skin { "ON" } else { "OFF" },
            if doc.sym_x { "X" } else { "-" },
            if doc.sym_y { "Y" } else { "-" },
            if doc.tile_preview { "3x3" } else { "1x1" },
            if doc.playing { "PLAY" } else { "PAUSED" },
        );
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "cmd.status", "dotstudio", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `DotDocument` and `FsBackend`.
/// Handles all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    doc: &mut DotDocument,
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
            SemanticAction::Focus => SemanticOutcome::Ok,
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
        NID_EXPORT_SHEET if is_click => {
            if let Err(e) = doc.export_spritesheet_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_ATLAS if is_click => {
            if let Err(e) = doc.export_atlas_to_fs(fs) {
                doc.status = format!("Atlas export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GPL if is_click => {
            if let Err(e) = doc.export_gpl_to_fs(fs) {
                doc.status = format!("GPL export failed: {e}");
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
        NID_SYM_X if is_toggle => {
            doc.toggle_sym_x();
            SemanticOutcome::Ok
        }
        NID_SYM_Y if is_toggle => {
            doc.toggle_sym_y();
            SemanticOutcome::Ok
        }
        NID_TILE_PREVIEW if is_toggle => {
            doc.toggle_tile_preview();
            SemanticOutcome::Ok
        }
        NID_ONION_SKIN if is_toggle => {
            doc.toggle_onion_skin();
            SemanticOutcome::Ok
        }
        NID_GRID if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_zoom(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_zoom(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FPS_8 if is_click => {
            doc.set_fps(8);
            SemanticOutcome::Ok
        }
        NID_FPS_12 if is_click => {
            doc.set_fps(12);
            SemanticOutcome::Ok
        }
        NID_FPS_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => handle_fps_arg(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PLAY_PAUSE if is_toggle => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.tool = Tool::from_index((id - NID_TOOL_BASE) as usize);
            doc.status = format!("Tool: {} ({})", doc.tool.name(), doc.tool.shortcut());
            SemanticOutcome::Ok
        }
        NID_PIXEL_PERFECT if is_toggle => {
            doc.toggle_pixel_perfect();
            SemanticOutcome::Ok
        }
        NID_FILL_SHAPES if is_toggle => {
            doc.toggle_fill_shapes();
            SemanticOutcome::Ok
        }
        NID_TOOL_MODE if is_click => {
            doc.cycle_tool_mode();
            SemanticOutcome::Ok
        }
        NID_SWAP_FG_BG if is_click => {
            doc.swap_fg_bg();
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + PALETTE_SLOTS as u32).contains(&id) && is_click => {
            let idx = (id - NID_SWATCH_BASE) as usize;
            if idx < doc.palette.len() {
                doc.set_swatch(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_IMPORT_PAL => match action {
            SemanticAction::SetValue(text) => {
                if let Err(e) = doc.import_palette_text(text) {
                    doc.status = format!("Palette import failed: {e}");
                    doc.sem_log
                        .log_error(now_ms(), NID_IMPORT_PAL, "palette.import", "palette", &e);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.import_palette_from_fs_or_cycle(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_HEX if is_click => {
            if let Err(e) = doc.export_hex_to_fs(fs) {
                doc.status = format!("HEX export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PAL if is_click => {
            if let Err(e) = doc.export_jasc_pal_to_fs(fs) {
                doc.status = format!("PAL export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        id if (NID_SIZE_BASE..NID_SIZE_BASE + CANVAS_PRESETS.len() as u32).contains(&id)
            && is_click =>
        {
            let dim = CANVAS_PRESETS[(id - NID_SIZE_BASE) as usize];
            doc.resize_canvas(dim, dim);
            SemanticOutcome::Ok
        }
        NID_FLIP_H if is_click => {
            doc.flip_active_layer_h();
            SemanticOutcome::Ok
        }
        NID_FLIP_V if is_click => {
            doc.flip_active_layer_v();
            SemanticOutcome::Ok
        }
        NID_CLEAR_LAYER if is_click => {
            doc.clear_active_layer();
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_LOOP if is_toggle => {
            doc.toggle_loop();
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
        NID_TIMELINE_PREV => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_timeline(-4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_timeline_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_NEXT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_timeline(4);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_timeline_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_TIMELINE_AREA => match action {
            SemanticAction::Scroll(arg) => handle_timeline_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYERS_LIST => match action {
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_visible((id - NID_LAYER_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_LOCK_BASE..NID_LAYER_LOCK_BASE + LAYER_COUNT as u32).contains(&id)
            && is_toggle =>
        {
            doc.toggle_layer_locked((id - NID_LAYER_LOCK_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_SEL_BASE..NID_LAYER_SEL_BASE + LAYER_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_layer((id - NID_LAYER_SEL_BASE) as usize);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_FRAME_CELL_BASE..NID_FRAME_CELL_BASE + MAX_TIMELINE_COLS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_timeline_scroll(doc, arg);
            }
            let col = (id - NID_FRAME_CELL_BASE) as usize;
            let fidx = doc.timeline_scroll + col;
            if fidx >= doc.frames.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.select_frame(fidx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CANVAS => match action {
            SemanticAction::SetValue(cmd) => match doc.exec_canvas_command(cmd) {
                Ok(_) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Canvas cmd error: {e}");
                    doc.sem_log.log_error(now_ms(), NID_CANVAS, "canvas.cmd", "canvas", &e);
                    SemanticOutcome::Unsupported
                }
            },
            SemanticAction::Command(cmd) => match doc.exec_canvas_command(cmd) {
                Ok(ops) => {
                    doc.sem_log.log_cmd(
                        now_ms(),
                        LogActor::Agent,
                        0,
                        "cmd.canvas",
                        "canvas",
                        &format!("{ops} ops"),
                    );
                    SemanticOutcome::Ok
                }
                Err(_) => execute_command(doc, fs, cmd),
            },
            SemanticAction::Scroll(arg) => handle_canvas_scroll(doc, arg),
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Invoke => {
                let (cx, cy) = doc.cursor_px;
                let col = doc.fg_color;
                doc.push_undo();
                doc.plot_pixel(cx, cy, col);
                doc.status = format!("Plotted pixel at ({cx},{cy})");
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
