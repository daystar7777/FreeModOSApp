//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` dispatcher
//! for ShotCraft.
//!
//! Exposes `NID_APP_CTL` (`id=1`), labeled interactive controls with `CAP_*` capability bits,
//! `Role::Canvas`, `Role::Slider`, `Role::ScrollArea` + `parent_id` links (strictly <= `MAX_NODES`,
//! validated via `assert_valid_v3(900, 600)`), and full annotation/blur/crop/mockup/export commands.

use alloc::format;
use alloc::string::String;

use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use gui_core::Rect;
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{AppState, FocusArea, Layout, ANNS_VISIBLE, FILES_VISIBLE, WIN_W};
use crate::model::{
    Backdrop, Tool, COLOR_NAMES, MAX_STROKE, MIN_STROKE, PADDING_OPTIONS, RADIUS_OPTIONS,
};

// ============================================================================
// Stable Semantic Node IDs (Non-Zero, Unique; NID_APP_CTL = 1 is reserved)
// ============================================================================

// Row 1 Toolbar (10..=22)
pub const NID_RESET_DEMO: u32 = 10;
pub const NID_SCAN_TOP: u32 = 11;
pub const NID_SAVE_JSON: u32 = 12;
pub const NID_EXP_PNG: u32 = 13;
pub const NID_EXP_PDF: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_DEL_TOP: u32 = 17;
pub const NID_CLEAR_ALL: u32 = 18;
pub const NID_ZOOM_OUT: u32 = 19;
pub const NID_ZOOM_FIT: u32 = 20;
pub const NID_ZOOM_IN: u32 = 21;
pub const NID_INFO_PILL: u32 = 22;

// Row 2 Presentation Mockup Strip (30..=49)
pub const NID_BACKDROP_BASE: u32 = 30; // 30..=35 (6 backdrops)
pub const NID_PADDING_BASE: u32 = 36;  // 36..=39 (4 paddings: 0, 16, 28, 40)
pub const NID_RADIUS_BASE: u32 = 40;   // 40..=42 (3 corner radii: 0, 8, 16)
pub const NID_CHROME_TOGGLE: u32 = 43;
pub const NID_SHADOW_TOGGLE: u32 = 44;
pub const NID_SELECT_MODE: u32 = 45;

// Left Tool & Style Dock (50..=69)
pub const NID_TOOL_BASE: u32 = 50;     // 50..=56 (7 tools)
pub const NID_COLOR_BASE: u32 = 57;    // 57..=62 (6 annotation colors)
pub const NID_STROKE_MINUS: u32 = 63;
pub const NID_STROKE_PLUS: u32 = 64;
pub const NID_CALLOUT_TEXT: u32 = 65;
pub const NID_APPLY_CALLOUT: u32 = 66;
pub const NID_STROKE_PILL: u32 = 67;

// Center Canvas Viewport (70)
pub const NID_CANVAS: u32 = 70;

// Right Sidebar — Annotations (80..=99)
pub const NID_ANN_UP: u32 = 80;
pub const NID_ANN_DOWN: u32 = 81;
pub const NID_ANN_LIST: u32 = 82;
pub const NID_ANN_ITEM_BASE: u32 = 83; // 83..=88 (up to 6 visible rows)
pub const NID_ANN_PREV: u32 = 90;
pub const NID_ANN_NEXT: u32 = 91;
pub const NID_ANN_DUP: u32 = 92;
pub const NID_ANN_DEL: u32 = 93;

// Right Sidebar — Files & Filename (100..=119)
pub const NID_SCAN_FILES: u32 = 100;
pub const NID_FILE_LIST: u32 = 101;
pub const NID_FILE_ITEM_BASE: u32 = 102; // 102..=106 (up to 5 visible rows)
pub const NID_FILES_UP: u32 = 108;
pub const NID_FILES_DOWN: u32 = 109;
pub const NID_LOAD_DEMO_SIDE: u32 = 110;
pub const NID_FILENAME: u32 = 111;

// Bottom Status Bar (120)
pub const NID_STATUS: u32 = 120;

/// Complete declarative Semantic Control v3 command surface for ShotCraft.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<arrow|step|rect|highlight|text|mosaic|redact|select>",
        summary: "Select annotation tool",
    },
    CommandSpec {
        verb: "arrow",
        args: "x0 y0 x1 y1",
        summary: "Draw arrow annotation",
    },
    CommandSpec {
        verb: "step",
        args: "x y",
        summary: "Place numbered step badge",
    },
    CommandSpec {
        verb: "rect",
        args: "x0 y0 x1 y1",
        summary: "Draw focus box",
    },
    CommandSpec {
        verb: "highlight",
        args: "x0 y0 x1 y1",
        summary: "Draw marker highlight",
    },
    CommandSpec {
        verb: "text",
        args: "x y <LABEL>",
        summary: "Place text pill callout",
    },
    CommandSpec {
        verb: "mosaic",
        args: "x0 y0 x1 y1",
        summary: "Blur/pixelate 8x8 region",
    },
    CommandSpec {
        verb: "redact",
        args: "x0 y0 x1 y1",
        summary: "Black out sensitive box",
    },
    CommandSpec {
        verb: "crop",
        args: "x=<N> y=<N> w=<N> h=<N>",
        summary: "Crop capture image",
    },
    CommandSpec {
        verb: "color",
        args: "<0..5|name>",
        summary: "Set annotation color",
    },
    CommandSpec {
        verb: "stroke",
        args: "<2..6|+N|-N|inc|dec>",
        summary: "Adjust stroke width",
    },
    CommandSpec {
        verb: "callout",
        args: "<TEXT>",
        summary: "Set/add callout pill",
    },
    CommandSpec {
        verb: "backdrop",
        args: "<ocean|sunset|aurora|cyber|slate|none>",
        summary: "Set mockup backdrop",
    },
    CommandSpec {
        verb: "padding",
        args: "<0|16|28|40>",
        summary: "Set mockup padding px",
    },
    CommandSpec {
        verb: "radius",
        args: "<0|8|16>",
        summary: "Set corner radius px",
    },
    CommandSpec {
        verb: "chrome",
        args: "[on|off|toggle]",
        summary: "Toggle window chrome",
    },
    CommandSpec {
        verb: "shadow",
        args: "[on|off|toggle]",
        summary: "Toggle soft shadow",
    },
    CommandSpec {
        verb: "move",
        args: "dx=<N> dy=<N>",
        summary: "Nudge selected item",
    },
    CommandSpec {
        verb: "select",
        args: "<id|next|prev|mode>",
        summary: "Select annotation/mode",
    },
    CommandSpec {
        verb: "reorder",
        args: "<up|down>",
        summary: "Reorder z-order",
    },
    CommandSpec {
        verb: "duplicate",
        args: "",
        summary: "Duplicate selection",
    },
    CommandSpec {
        verb: "delete",
        args: "",
        summary: "Delete selection",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear annotations",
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
        verb: "zoom",
        args: "<fit|in|out|+N|-N|=N>",
        summary: "Adjust canvas zoom",
    },
    CommandSpec {
        verb: "filename",
        args: "<NAME>",
        summary: "Set export filename",
    },
    CommandSpec {
        verb: "scan",
        args: "",
        summary: "Scan capture files",
    },
    CommandSpec {
        verb: "open",
        args: "<path|idx>",
        summary: "Open image/project",
    },
    CommandSpec {
        verb: "save.json",
        args: "",
        summary: "Save .shot.json",
    },
    CommandSpec {
        verb: "export.png",
        args: "",
        summary: "Export composited PNG",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export annotated PDF",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset demo capture",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh canvas status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ShotCraft.
pub fn schema_json(state: &AppState, l: &Layout) -> String {
    let tree = build_semantic_tree(state, l);
    app_semantic::format_schema_json("shotcraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Replay entries recorded on a temporary domain logger into the primary logger.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_ts: u64) {
    for e in src.entries() {
        let ts = if e.ts_ms == 0 { fallback_ts } else { e.ts_ms };
        dst.record(
            ts,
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

/// Build the complete, deterministic OS-native Semantic Control v3 `SemanticTree` for ShotCraft.
pub fn build_semantic_tree(state: &AppState, l: &Layout) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let zoom = state.effective_zoom_pct(l.canvas);

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{}x{} | {} ann ({} red) | {} | {}% | {}",
        state.doc.capture.width,
        state.doc.capture.height,
        state.doc.annotations.len(),
        state.doc.redaction_count(),
        state.doc.active_tool.short_badge(),
        zoom,
        state.status
    );
    tree.app_control(
        Rect::from_xywh(0, 0, WIN_W, 32),
        "ShotCraft Control",
        &ctl_summary,
    );

    // 1. Row 1 Toolbar
    tree.button(NID_RESET_DEMO, l.btn_demo, "Reset Demo Capture", true, false);
    tree.button(NID_SCAN_TOP, l.btn_scan_top, "Scan Capture Files", true, false);
    tree.button(NID_SAVE_JSON, l.btn_save_json, "Save Shot JSON", true, false);
    tree.button(NID_EXP_PNG, l.btn_exp_png, "Export Annotated PNG", true, false);
    tree.button(NID_EXP_PDF, l.btn_exp_pdf, "Export Annotated PDF", true, false);
    tree.button(NID_UNDO, l.btn_undo, "Undo", state.doc.undo_len() > 0, false);
    tree.button(NID_REDO, l.btn_redo, "Redo", state.doc.redo_len() > 0, false);
    tree.button(
        NID_DEL_TOP,
        l.btn_del_top,
        "Delete Selected Annotation",
        state.doc.selected_id.is_some(),
        false,
    );
    tree.button(
        NID_CLEAR_ALL,
        l.btn_clear,
        "Clear All Annotations",
        !state.doc.annotations.is_empty(),
        false,
    );
    tree.button(NID_ZOOM_OUT, l.btn_zoom_out, "Zoom Out", zoom > 25, false);
    {
        let mut z_st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_INVOKE
            | CAP_ADJUST
            | CAP_SET_VALUE;
        if state.zoom_fit {
            z_st |= ST_SELECTED;
        }
        let z_val = if state.zoom_fit {
            format!("{}% (Fit)", zoom)
        } else {
            format!("{}%", zoom)
        };
        tree.push(NID_ZOOM_FIT, Role::Slider, z_st, l.btn_zoom_fit, "Zoom Fit", &z_val);
    }
    tree.button(NID_ZOOM_IN, l.btn_zoom_in, "Zoom In", zoom < 300, false);
    {
        let info = format!(
            "{}x{} -> {}x{} | {} ann",
            state.doc.capture.width,
            state.doc.capture.height,
            state.composite.width,
            state.composite.height,
            state.doc.annotations.len()
        );
        tree.label_val(NID_INFO_PILL, l.info_pill, "Canvas Info", &info);
    }

    // 2. Row 2 Presentation Mockup Strip
    for (i, &(bg, rect)) in l.backdrop_btns.iter().enumerate() {
        tree.button(
            NID_BACKDROP_BASE + i as u32,
            rect,
            &format!("Backdrop: {}", bg.label()),
            true,
            state.doc.mockup.backdrop == bg,
        );
    }
    for (i, &(pad, rect)) in l.padding_btns.iter().enumerate() {
        tree.button(
            NID_PADDING_BASE + i as u32,
            rect,
            &format!("Padding {}px", pad),
            true,
            state.doc.mockup.padding == pad,
        );
    }
    for (i, &(rad, rect)) in l.radius_btns.iter().enumerate() {
        tree.button(
            NID_RADIUS_BASE + i as u32,
            rect,
            &format!("Corner Radius {}px", rad),
            true,
            state.doc.mockup.corner_radius == rad,
        );
    }
    tree.checkbox(
        NID_CHROME_TOGGLE,
        l.btn_chrome,
        "Window Chrome",
        state.doc.mockup.window_chrome,
        true,
    );
    tree.checkbox(
        NID_SHADOW_TOGGLE,
        l.btn_shadow,
        "Soft Shadow",
        state.doc.mockup.soft_shadow,
        true,
    );
    tree.checkbox(
        NID_SELECT_MODE,
        l.btn_select_mode,
        "Select Move Mode",
        state.select_mode,
        true,
    );

    // 3. Left Tool & Style Dock
    for (i, &(tool, rect)) in l.tool_btns.iter().enumerate() {
        tree.button(
            NID_TOOL_BASE + i as u32,
            rect,
            tool.label(),
            true,
            !state.select_mode && state.doc.active_tool == tool,
        );
    }
    for (i, &rect) in l.swatch_rects.iter().enumerate() {
        tree.button(
            NID_COLOR_BASE + i as u32,
            rect,
            &format!("Color: {}", COLOR_NAMES[i]),
            true,
            state.doc.color_index == i,
        );
    }
    tree.button(
        NID_STROKE_MINUS,
        l.btn_stroke_minus,
        "Stroke Width -",
        state.doc.stroke_width > MIN_STROKE,
        false,
    );
    tree.slider(
        NID_STROKE_PILL,
        l.stroke_pill,
        "Stroke Width",
        &format!("{}px", state.doc.stroke_width),
        true,
        false,
    );
    tree.button(
        NID_STROKE_PLUS,
        l.btn_stroke_plus,
        "Stroke Width +",
        state.doc.stroke_width < MAX_STROKE,
        false,
    );
    tree.textbox(
        NID_CALLOUT_TEXT,
        l.callout_box,
        "Callout Pill Label",
        &state.doc.callout_text,
        state.focus == FocusArea::CalloutText,
    );
    tree.button(
        NID_APPLY_CALLOUT,
        l.btn_apply_callout,
        "Apply or Add Text Callout",
        true,
        false,
    );

    // 4. Center Presentation Canvas (Role::Canvas with CAP_COMMAND | CAP_SET_VALUE | CAP_SCROLL | CAP_ADJUST)
    {
        let val = format!(
            "{}x{} | Mockup {}x{} | {} | Tool: {} | {} ann ({} redacted)",
            state.doc.capture.width,
            state.doc.capture.height,
            state.composite.width,
            state.composite.height,
            state.doc.mockup.backdrop.label(),
            state.doc.active_tool.label(),
            state.doc.annotations.len(),
            state.doc.redaction_count()
        );
        let mut cst = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SET_VALUE
            | CAP_SCROLL
            | CAP_ADJUST;
        if state.focus == FocusArea::Canvas {
            cst |= ST_FOCUSED;
        }
        tree.push(
            NID_CANVAS,
            Role::Canvas,
            cst,
            l.canvas,
            "ShotCraft Presentation Canvas",
            &val,
        );
    }

    // 5. Right Sidebar — Annotations ScrollArea & child items
    let has_sel = state.doc.selected_id.is_some();
    let sel_idx = state.doc.selected_index();
    tree.button(
        NID_ANN_UP,
        l.btn_ann_up,
        "Move Annotation Up",
        sel_idx.map(|i| i > 0).unwrap_or(false),
        false,
    );
    tree.button(
        NID_ANN_DOWN,
        l.btn_ann_down,
        "Move Annotation Down",
        sel_idx.map(|i| i + 1 < state.doc.annotations.len()).unwrap_or(false),
        false,
    );
    tree.scrollarea(
        NID_ANN_LIST,
        l.ann_list_rect,
        "Annotations List",
        &format!("{} items (off={})", state.doc.annotations.len(), state.ann_scroll),
    );
    for slot in 0..ANNS_VISIBLE {
        let idx = state.ann_scroll + slot;
        let Some(ann) = state.doc.annotations.get(idx) else {
            break;
        };
        let selected = state.doc.selected_id == Some(ann.id);
        tree.list_item_in(
            NID_ANN_ITEM_BASE + slot as u32,
            NID_ANN_LIST,
            l.ann_rows[slot],
            &format!("#{} {}", ann.id, ann.kind.short_badge()),
            &ann.summary(),
            selected,
        );
    }
    tree.button(
        NID_ANN_PREV,
        l.btn_ann_prev,
        "Previous Annotation",
        !state.doc.annotations.is_empty(),
        false,
    );
    tree.button(
        NID_ANN_NEXT,
        l.btn_ann_next,
        "Next Annotation",
        !state.doc.annotations.is_empty(),
        false,
    );
    tree.button(NID_ANN_DUP, l.btn_ann_dup, "Duplicate Annotation", has_sel, false);
    tree.button(NID_ANN_DEL, l.btn_ann_del, "Delete Annotation", has_sel, false);

    // 6. Right Sidebar — Capture Files ScrollArea & Export Filename
    tree.button(
        NID_SCAN_FILES,
        l.btn_scan_files,
        "Refresh /home & Pictures",
        true,
        false,
    );
    tree.scrollarea(
        NID_FILE_LIST,
        l.file_list_rect,
        "Capture Files List",
        &format!("{} files (off={})", state.files.len(), state.file_scroll),
    );
    for slot in 0..FILES_VISIBLE {
        let idx = state.file_scroll + slot;
        let Some(ent) = state.files.get(idx) else {
            break;
        };
        let selected = state.doc.source_path == ent.path;
        tree.list_item_in(
            NID_FILE_ITEM_BASE + slot as u32,
            NID_FILE_LIST,
            l.file_rows[slot],
            &format!("[{}] {}", ent.badge, ent.name),
            &ent.path,
            selected,
        );
    }
    tree.button(
        NID_FILES_UP,
        l.btn_files_up,
        "Scroll Files Up",
        state.file_scroll > 0,
        false,
    );
    tree.button(
        NID_FILES_DOWN,
        l.btn_files_down,
        "Scroll Files Down",
        state.file_scroll + FILES_VISIBLE < state.files.len(),
        false,
    );
    tree.button(
        NID_LOAD_DEMO_SIDE,
        l.btn_load_demo_side,
        "Load Demo Capture",
        true,
        state.doc.is_demo,
    );
    tree.textbox(
        NID_FILENAME,
        l.filename_box,
        "Export Filename",
        &state.filename,
        state.focus == FocusArea::Filename,
    );

    // 7. Bottom Status Bar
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

fn handle_zoom_arg(state: &mut AppState, l: &Layout, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        state.zoom_to_fit();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") || verb_eq(s, "up") {
        state.zoom_in(l.canvas);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") || verb_eq(s, "down") {
        state.zoom_out(l.canvas);
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let cur = state.effective_zoom_pct(l.canvas);
    let Some(next) = parse_adjust_delta(clean, cur, 25, 25, 300) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_zoom(next);
    SemanticOutcome::Ok
}

fn handle_stroke_arg(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    let clean = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix("PX"))
        .unwrap_or(s)
        .trim();
    let Some(next) = parse_adjust_delta(
        clean,
        state.doc.stroke_width as i32,
        1,
        MIN_STROKE as i32,
        MAX_STROKE as i32,
    ) else {
        return SemanticOutcome::Unsupported;
    };
    state.set_stroke(next as u8);
    SemanticOutcome::Ok
}

fn handle_ann_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.doc.annotations.len().saturating_sub(ANNS_VISIBLE);
    let next = if verb_eq(s, "up") {
        state.ann_scroll.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (state.ann_scroll + 1).min(max_s)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.ann_scroll.saturating_sub(ANNS_VISIBLE)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (state.ann_scroll + ANNS_VISIBLE).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) = parse_adjust_delta(s, state.ann_scroll as i32, 1, 0, max_s as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.ann_scroll = next;
    state.status = format!("Annotations scroll {}/{}", state.ann_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_file_scroll(state: &mut AppState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = state.files.len().saturating_sub(FILES_VISIBLE);
    let next = if verb_eq(s, "up") {
        state.file_scroll.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (state.file_scroll + 1).min(max_s)
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.file_scroll.saturating_sub(FILES_VISIBLE)
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        (state.file_scroll + FILES_VISIBLE).min(max_s)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_s
    } else if let Some(v) = parse_adjust_delta(s, state.file_scroll as i32, 1, 0, max_s as i32) {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    state.file_scroll = next;
    state.status = format!("Files scroll {}/{}", state.file_scroll, max_s);
    SemanticOutcome::Ok
}

fn parse_color_idx(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(n) = t.parse::<usize>() {
        return (n < COLOR_NAMES.len()).then_some(n);
    }
    if verb_eq(t, "red") || verb_eq(t, "coral") {
        Some(0)
    } else if verb_eq(t, "amber") || verb_eq(t, "gold") || verb_eq(t, "yellow") {
        Some(1)
    } else if verb_eq(t, "cyan") || verb_eq(t, "sky") || verb_eq(t, "blue") {
        Some(2)
    } else if verb_eq(t, "emerald") || verb_eq(t, "green") {
        Some(3)
    } else if verb_eq(t, "violet") || verb_eq(t, "purple") {
        Some(4)
    } else if verb_eq(t, "white") {
        Some(5)
    } else {
        None
    }
}

fn parse_backdrop(s: &str) -> Option<Backdrop> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return Backdrop::ALL.get(idx).copied();
    }
    if let Some(bg) = Backdrop::from_json_key(&t.to_ascii_lowercase()) {
        return Some(bg);
    }
    if verb_eq(t, "ocean") {
        Some(Backdrop::OceanDusk)
    } else if verb_eq(t, "sunset") || verb_eq(t, "rose") {
        Some(Backdrop::SunsetRose)
    } else if verb_eq(t, "aurora") || verb_eq(t, "mint") {
        Some(Backdrop::AuroraMint)
    } else if verb_eq(t, "cyber") || verb_eq(t, "violet") {
        Some(Backdrop::CyberViolet)
    } else if verb_eq(t, "slate") || verb_eq(t, "dark") {
        Some(Backdrop::SlateStudio)
    } else if verb_eq(t, "transparent") || verb_eq(t, "none") {
        Some(Backdrop::Transparent)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against `AppState`.
pub fn execute_command<F: FsBackend>(
    state: &mut AppState,
    l: &Layout,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    // Annotation drawing commands (also accept `blur` alias for `mosaic`)
    if verb_eq(verb, "blur") {
        let rewritten = format!("mosaic {args}");
        return match state.execute_annotation_command(&rewritten) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                state.status = e;
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "arrow")
        || verb_eq(verb, "step")
        || verb_eq(verb, "rect")
        || verb_eq(verb, "highlight")
        || verb_eq(verb, "text")
        || verb_eq(verb, "mosaic")
        || verb_eq(verb, "redact")
    {
        return match state.execute_annotation_command(raw) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                state.status = e;
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "tool") {
        let a = args.trim();
        if verb_eq(a, "select") || verb_eq(a, "move") {
            state.select_mode = true;
            state.status = String::from("Select/Move Mode (drag annotation or Arrow keys to nudge)");
            return SemanticOutcome::Ok;
        }
        let tool = if verb_eq(a, "blur") {
            Some(Tool::Mosaic)
        } else {
            Tool::from_json_key(&a.to_ascii_lowercase())
        };
        let Some(t) = tool else {
            return SemanticOutcome::Unsupported;
        };
        state.set_tool(t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "crop") {
        let x = parse_kv_arg(args, "x").and_then(|v| v.parse::<i32>().ok());
        let y = parse_kv_arg(args, "y").and_then(|v| v.parse::<i32>().ok());
        let w = parse_kv_arg(args, "w").and_then(|v| v.parse::<i32>().ok());
        let h = parse_kv_arg(args, "h").and_then(|v| v.parse::<i32>().ok());
        let (x, y, w, h) = match (x, y, w, h) {
            (Some(x), Some(y), Some(w), Some(h)) => (x, y, w, h),
            _ => {
                // Support positional `crop x y w h`
                let mut it = args.split_whitespace();
                let (Some(a), Some(b), Some(c), Some(d)) =
                    (it.next(), it.next(), it.next(), it.next())
                else {
                    return SemanticOutcome::Unsupported;
                };
                let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
                    a.parse::<i32>(),
                    b.parse::<i32>(),
                    c.parse::<i32>(),
                    d.parse::<i32>(),
                ) else {
                    return SemanticOutcome::Unsupported;
                };
                (x, y, w, h)
            }
        };
        return match state.crop_capture(x, y, w, h) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                state.status = e.clone();
                state.sem_log.log_error(0, NID_CANVAS, "crop", "capture", &e);
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "color") {
        let Some(idx) = parse_color_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_color_index(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stroke") {
        return handle_stroke_arg(state, args);
    }

    if verb_eq(verb, "callout") {
        let clean: String = unquote_if_wrapped(args)
            .chars()
            .filter(|c| (*c as u32) >= 0x20)
            .take(32)
            .collect();
        if clean.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.doc.callout_text = clean;
        state.apply_or_insert_callout();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "backdrop") || verb_eq(verb, "bg") {
        let Some(bg) = parse_backdrop(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_backdrop(bg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "padding") {
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim());
        let Ok(pad) = clean.parse::<u16>() else {
            return SemanticOutcome::Unsupported;
        };
        if !PADDING_OPTIONS.contains(&pad) {
            return SemanticOutcome::Unsupported;
        }
        state.set_padding(pad);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "radius") {
        let clean = args.trim().strip_suffix("px").unwrap_or(args.trim());
        let Ok(rad) = clean.parse::<u16>() else {
            return SemanticOutcome::Unsupported;
        };
        if !RADIUS_OPTIONS.contains(&rad) {
            return SemanticOutcome::Unsupported;
        }
        state.set_corner_radius(rad);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "chrome") {
        let a = args.trim();
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !state.doc.mockup.window_chrome
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if want != state.doc.mockup.window_chrome {
            state.toggle_window_chrome();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shadow") {
        let a = args.trim();
        let want = if a.is_empty() || verb_eq(a, "toggle") {
            !state.doc.mockup.soft_shadow
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            true
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if want != state.doc.mockup.soft_shadow {
            state.toggle_soft_shadow();
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") || verb_eq(verb, "nudge") {
        let dx_arg = parse_kv_arg(args, "dx");
        let dy_arg = parse_kv_arg(args, "dy");
        if dx_arg.is_none() && dy_arg.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0,
        };
        return if state.nudge_selected(dx, dy) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "mode") || verb_eq(a, "toggle") {
            state.toggle_select_mode();
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "next") {
            if state.doc.select_cycle(1) {
                state.ensure_selected_visible();
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(a, "prev") {
            if state.doc.select_cycle(-1) {
                state.ensure_selected_visible();
            }
            return SemanticOutcome::Ok;
        }
        if let Ok(id) = a.parse::<u32>() {
            if let Some(ann) = state.doc.annotations.iter().find(|x| x.id == id) {
                let sum = ann.summary();
                state.doc.selected_id = Some(id);
                state.ensure_selected_visible();
                state.status = format!("Selected {sum}");
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "reorder") {
        let a = args.trim();
        let delta = if verb_eq(a, "up") || verb_eq(a, "back") {
            -1
        } else if verb_eq(a, "down") || verb_eq(a, "front") {
            1
        } else {
            return SemanticOutcome::Unsupported;
        };
        if state.doc.reorder_selected(delta) {
            state.ensure_selected_visible();
            state.recomposite();
            state.status = if delta < 0 {
                String::from("Moved annotation earlier in z-order")
            } else {
                String::from("Moved annotation later in z-order")
            };
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        if state.doc.duplicate_selected().is_some() {
            state.ensure_selected_visible();
            state.recomposite();
            state.status = String::from("Duplicated selected annotation");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        state.delete_selected();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        state.clear_all();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        state.undo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        state.redo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        return handle_zoom_arg(state, l, args);
    }

    if verb_eq(verb, "filename") {
        let clean: String = unquote_if_wrapped(args)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .take(36)
            .collect();
        if clean.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.filename = clean;
        state.status = format!("Export filename: {}", state.filename);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scan") {
        state.scan_capture_files(fs);
        let detail = format!("{} files", state.files.len());
        state
            .sem_log
            .log_file(0, LogActor::Agent, "files.scan", "/home", &detail);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "open") {
        let target = unquote_if_wrapped(args);
        if target.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let path = if let Ok(idx) = target.parse::<usize>() {
            match state.files.get(idx) {
                Some(ent) => ent.path.clone(),
                None => return SemanticOutcome::Unsupported,
            }
        } else {
            String::from(target)
        };
        return match state.open_file_path(&path, fs) {
            Ok(()) => {
                let detail = format!("{}x{}", state.doc.capture.width, state.doc.capture.height);
                state
                    .sem_log
                    .log_file(0, LogActor::Agent, "file.open", &path, &detail);
                SemanticOutcome::Ok
            }
            Err(e) => {
                state.status = format!("Open failed: {e}");
                state
                    .sem_log
                    .log_error(0, NID_FILE_LIST, "file.open", &path, &e);
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "save.json") || verb_eq(verb, "save") {
        match state.save_shot_json(fs) {
            Ok(path) => {
                let detail = format!("{} ann", state.doc.annotations.len());
                state
                    .sem_log
                    .log_file(0, LogActor::Agent, "save.json", &path, &detail);
            }
            Err(e) => {
                state.status = format!("Save JSON failed: {e}");
                state
                    .sem_log
                    .log_error(0, NID_SAVE_JSON, "save.json", &state.filename, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.png") || verb_eq(verb, "png") {
        match state.export_png(fs) {
            Ok(path) => {
                let detail = format!("{}x{}", state.composite.width, state.composite.height);
                state
                    .sem_log
                    .log_file(0, LogActor::Agent, "export.png", &path, &detail);
            }
            Err(e) => {
                state.status = format!("Export PNG failed: {e}");
                state
                    .sem_log
                    .log_error(0, NID_EXP_PNG, "export.png", &state.filename, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export.pdf") || verb_eq(verb, "pdf") {
        match state.export_pdf(fs) {
            Ok(path) => {
                let detail = format!("{}x{}", state.composite.width, state.composite.height);
                state
                    .sem_log
                    .log_file(0, LogActor::Agent, "export.pdf", &path, &detail);
            }
            Err(e) => {
                state.status = format!("Export PDF failed: {e}");
                state
                    .sem_log
                    .log_error(0, NID_EXP_PDF, "export.pdf", &state.filename, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reset") {
        state.reset_demo();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: tool arrow step rect highlight text mosaic redact crop color stroke backdrop zoom save.json export.png/pdf",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state, l);
        state.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let zoom = state.effective_zoom_pct(l.canvas);
        state.status = format!(
            "{}x{} -> {}x{} | {} ann ({} red) | {} | {}% | {}",
            state.doc.capture.width,
            state.doc.capture.height,
            state.composite.width,
            state.composite.height,
            state.doc.annotations.len(),
            state.doc.redaction_count(),
            state.doc.mockup.backdrop.label(),
            zoom,
            state.filename
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch zero-coordinate OS-native `SemanticAction` directly onto `AppState`.
pub fn handle_semantic_act<F: FsBackend>(
    state: &mut AppState,
    l: &Layout,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_DEMO | NID_LOAD_DEMO_SIDE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.reset_demo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SCAN_TOP | NID_SCAN_FILES => match action {
            SemanticAction::Invoke => {
                state.scan_capture_files(fs);
                let detail = format!("{} files", state.files.len());
                state
                    .sem_log
                    .log_file(0, LogActor::Agent, "files.scan", "/home", &detail);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_JSON => match action {
            SemanticAction::Invoke => {
                match state.save_shot_json(fs) {
                    Ok(path) => {
                        let detail = format!("{} ann", state.doc.annotations.len());
                        state
                            .sem_log
                            .log_file(0, LogActor::Agent, "save.json", &path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Save JSON failed: {e}");
                        state
                            .sem_log
                            .log_error(0, NID_SAVE_JSON, "save.json", &state.filename, &e);
                    }
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PNG => match action {
            SemanticAction::Invoke => {
                match state.export_png(fs) {
                    Ok(path) => {
                        let detail = format!("{}x{}", state.composite.width, state.composite.height);
                        state
                            .sem_log
                            .log_file(0, LogActor::Agent, "export.png", &path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Export PNG failed: {e}");
                        state
                            .sem_log
                            .log_error(0, NID_EXP_PNG, "export.png", &state.filename, &e);
                    }
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXP_PDF => match action {
            SemanticAction::Invoke => {
                match state.export_pdf(fs) {
                    Ok(path) => {
                        let detail = format!("{}x{}", state.composite.width, state.composite.height);
                        state
                            .sem_log
                            .log_file(0, LogActor::Agent, "export.pdf", &path, &detail);
                    }
                    Err(e) => {
                        state.status = format!("Export PDF failed: {e}");
                        state
                            .sem_log
                            .log_error(0, NID_EXP_PDF, "export.pdf", &state.filename, &e);
                    }
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                state.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                state.redo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DEL_TOP | NID_ANN_DEL => match action {
            SemanticAction::Invoke => {
                state.delete_selected();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CLEAR_ALL => match action {
            SemanticAction::Invoke => {
                state.clear_all();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                state.zoom_out(l.canvas);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_zoom_arg(state, l, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.zoom_to_fit();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_zoom_arg(state, l, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                state.zoom_in(l.canvas);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_zoom_arg(state, l, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BACKDROP_BASE..NID_BACKDROP_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_BACKDROP_BASE) as usize;
                state.set_backdrop(Backdrop::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PADDING_BASE..NID_PADDING_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_PADDING_BASE) as usize;
                state.set_padding(PADDING_OPTIONS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_RADIUS_BASE..NID_RADIUS_BASE + 3).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_RADIUS_BASE) as usize;
                state.set_corner_radius(RADIUS_OPTIONS[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHROME_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_window_chrome();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHADOW_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_soft_shadow();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SELECT_MODE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.toggle_select_mode();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TOOL_BASE..NID_TOOL_BASE + 7).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_TOOL_BASE) as usize;
                state.set_tool(Tool::ALL[idx]);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_COLOR_BASE..NID_COLOR_BASE + 6).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_COLOR_BASE) as usize;
                state.set_color_index(idx);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_MINUS => match action {
            SemanticAction::Invoke => {
                state.adjust_stroke(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_stroke_arg(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_PILL => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_stroke_arg(state, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_PLUS => match action {
            SemanticAction::Invoke => {
                state.adjust_stroke(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => handle_stroke_arg(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_CALLOUT_TEXT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::CalloutText;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let clean: String = val
                    .chars()
                    .filter(|c| (*c as u32) >= 0x20)
                    .take(32)
                    .collect();
                state.doc.callout_text = clean;
                state.focus = FocusArea::CalloutText;
                state.status = format!("Callout label set: \"{}\"", state.doc.callout_text);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_APPLY_CALLOUT => match action {
            SemanticAction::Invoke => {
                state.apply_or_insert_callout();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Focus => {
                state.focus = FocusArea::Canvas;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                state.focus = FocusArea::Canvas;
                execute_command(state, l, fs, cmd)
            }
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                state.focus = FocusArea::Canvas;
                handle_zoom_arg(state, l, arg)
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_LIST => match action {
            SemanticAction::Scroll(arg) => handle_ann_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_UP => match action {
            SemanticAction::Invoke => {
                if state.doc.reorder_selected(-1) {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Moved annotation earlier in z-order");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_DOWN => match action {
            SemanticAction::Invoke => {
                if state.doc.reorder_selected(1) {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Moved annotation later in z-order");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ANN_ITEM_BASE..NID_ANN_ITEM_BASE + ANNS_VISIBLE as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_ann_scroll(state, arg);
            }
            let slot = (id - NID_ANN_ITEM_BASE) as usize;
            let idx = state.ann_scroll + slot;
            if let Some(ann) = state.doc.annotations.get(idx) {
                match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                        state.doc.selected_id = Some(ann.id);
                        state.status = format!("Selected {}", ann.summary());
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_ANN_PREV => match action {
            SemanticAction::Invoke => {
                if state.doc.select_cycle(-1) {
                    state.ensure_selected_visible();
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_NEXT => match action {
            SemanticAction::Invoke => {
                if state.doc.select_cycle(1) {
                    state.ensure_selected_visible();
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ANN_DUP => match action {
            SemanticAction::Invoke => {
                if state.doc.duplicate_selected().is_some() {
                    state.ensure_selected_visible();
                    state.recomposite();
                    state.status = String::from("Duplicated selected annotation");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILE_LIST => match action {
            SemanticAction::Scroll(arg) => handle_file_scroll(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILE_ITEM_BASE..NID_FILE_ITEM_BASE + FILES_VISIBLE as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_file_scroll(state, arg);
            }
            let slot = (id - NID_FILE_ITEM_BASE) as usize;
            let idx = state.file_scroll + slot;
            if let Some(entry) = state.files.get(idx).cloned() {
                match action {
                    SemanticAction::Invoke | SemanticAction::Select => {
                        match state.open_file_path(&entry.path, fs) {
                            Ok(()) => {
                                let detail = format!(
                                    "{}x{}",
                                    state.doc.capture.width, state.doc.capture.height
                                );
                                state.sem_log.log_file(
                                    0,
                                    LogActor::Agent,
                                    "file.open",
                                    &entry.path,
                                    &detail,
                                );
                            }
                            Err(e) => {
                                state.status = format!("Open failed: {e}");
                                state.sem_log.log_error(
                                    0,
                                    id,
                                    "file.open",
                                    &entry.path,
                                    &e,
                                );
                            }
                        }
                        SemanticOutcome::Ok
                    }
                    _ => SemanticOutcome::Unsupported,
                }
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_FILES_UP => match action {
            SemanticAction::Invoke => {
                state.file_scroll = state.file_scroll.saturating_sub(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_file_scroll(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILES_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = state.files.len().saturating_sub(FILES_VISIBLE);
                state.file_scroll = (state.file_scroll + 1).min(max_s);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_file_scroll(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.focus = FocusArea::Filename;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let clean: String = val
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
                    .take(36)
                    .collect();
                if !clean.is_empty() {
                    state.filename = clean;
                }
                state.focus = FocusArea::Filename;
                state.status = format!("Export filename: {}", state.filename);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_INFO_PILL | NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
