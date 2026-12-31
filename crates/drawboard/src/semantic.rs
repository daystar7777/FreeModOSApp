//! OS-Native Semantic UI v3 tree builder, command schema, and `OP_SEMANTIC_ACT` router for DrawBoard.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE, CAP_SET_VALUE,
    ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    fill_color_name, stroke_color_name, CanvasTheme, Document, PresetKind, ShapeKind, StrokeStyle,
    Tool,
};
use crate::layout::{self, CANVAS_RECT, MAX_VISIBLE_LAYERS, SWATCH_COUNT, TOOL_COUNT};

// Stable semantic node IDs (non-zero, unique; NID_APP_CTL = 1 is reserved):
// 10..29  : Drawing tools
pub const NID_TOOL_BASE: u32 = 10; // 10..=16

// 30..59  : Toolbar actions, checkboxes, inspector controls, layer scroll, zoom
pub const NID_UNDO: u32 = 30;
pub const NID_REDO: u32 = 31;
pub const NID_GRID: u32 = 32;
pub const NID_SNAP: u32 = 33;
pub const NID_THEME: u32 = 34;
pub const NID_PRESET: u32 = 35;
pub const NID_SAVE: u32 = 36;
pub const NID_EXPORT_SVG: u32 = 37;

pub const NID_WIDTH_BASE: u32 = 40; // 40..=42 (1px, 2px, 3px)
pub const NID_STYLE_BASE: u32 = 43; // 43..=45 (Solid, Dash, Sketch)
pub const NID_DUP: u32 = 46;
pub const NID_DEL: u32 = 47;
pub const NID_FRONT: u32 = 48;
pub const NID_BACK: u32 = 49;
pub const NID_CLEAR: u32 = 50;
pub const NID_LAYERS_UP: u32 = 51;
pub const NID_LAYERS_DOWN: u32 = 52;
pub const NID_ZOOM_OUT: u32 = 53;
pub const NID_ZOOM_RESET: u32 = 54;
pub const NID_ZOOM_IN: u32 = 55;

// 60..79  : Textboxes / inputs
pub const NID_LABEL_INPUT: u32 = 60;

// 80..119 : Color palette swatches & visible layer rows
pub const NID_STROKE_SWATCH_BASE: u32 = 80; // 80..=85
pub const NID_FILL_SWATCH_BASE: u32 = 86; // 86..=91
pub const NID_LAYER_ROW_BASE: u32 = 100; // 100..=106 (up to MAX_VISIBLE_LAYERS)

// 120..139: Canvas, layers scroll area, & live readable status/selection readouts
pub const NID_CANVAS: u32 = 120;
pub const NID_SELECTED_INFO: u32 = 121;
pub const NID_STATUS: u32 = 122;
pub const NID_LAYERS_SUMMARY: u32 = 123;
pub const NID_LAYERS_LIST: u32 = 124;

/// Complete declarative Semantic Control v3 command surface for DrawBoard.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<select|rect|ellipse|diamond|arrow|line|text>",
        summary: "Select active drawing tool",
    },
    CommandSpec {
        verb: "draw",
        args: "<rect|ellipse|diamond|arrow|line|text> x=<N> y=<N> w=<N> h=<N> [label=<TEXT>]",
        summary: "Create canvas shape without pixel drag",
    },
    CommandSpec {
        verb: "move",
        args: "dx=<N> dy=<N>",
        summary: "Move selected shape by delta",
    },
    CommandSpec {
        verb: "resize",
        args: "w=<N> h=<N>",
        summary: "Resize selected shape",
    },
    CommandSpec {
        verb: "stroke",
        args: "<0..5>",
        summary: "Set stroke color swatch",
    },
    CommandSpec {
        verb: "fill",
        args: "<0..5>",
        summary: "Set fill color swatch",
    },
    CommandSpec {
        verb: "width",
        args: "<1|2|3>",
        summary: "Set stroke width in px",
    },
    CommandSpec {
        verb: "style",
        args: "<solid|dash|sketch>",
        summary: "Set stroke style",
    },
    CommandSpec {
        verb: "label",
        args: "<TEXT>",
        summary: "Set label of selected shape",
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
        verb: "duplicate",
        args: "",
        summary: "Duplicate selected shape",
    },
    CommandSpec {
        verb: "delete",
        args: "",
        summary: "Delete selected shape",
    },
    CommandSpec {
        verb: "front",
        args: "",
        summary: "Bring selected shape to front",
    },
    CommandSpec {
        verb: "back",
        args: "",
        summary: "Send selected shape to back",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear all shapes from canvas",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle canvas grid visibility",
    },
    CommandSpec {
        verb: "snap",
        args: "<on|off|toggle>",
        summary: "Toggle 20px grid snapping",
    },
    CommandSpec {
        verb: "theme",
        args: "<toggle|dark|light>",
        summary: "Switch dark or light paper canvas",
    },
    CommandSpec {
        verb: "preset",
        args: "<next|0..2>",
        summary: "Load starter diagram preset",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|reset|in|out>",
        summary: "Adjust or reset canvas zoom",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<idx>",
        summary: "Select layer by list index (0=top)",
    },
    CommandSpec {
        verb: "layer.scroll",
        args: "<up|down|top|bottom>",
        summary: "Scroll layers list",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save scene.dbd to appdata",
    },
    CommandSpec {
        verb: "export_svg",
        args: "",
        summary: "Export diagram.svg",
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
        summary: "Refresh full document status summary",
    },
];

/// Side-effect requested by a semantic action that requires OS VFS I/O on FreeModOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    SaveScene,
    ExportSvg,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DrawBoard.
pub fn schema_json(doc: &Document, layer_scroll: usize) -> String {
    let tree = build_semantic_tree(doc, layer_scroll);
    app_semantic::format_schema_json("drawboard", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete OS-Native Semantic UI v3 tree from exact window-local rects painted by DrawBoard.
pub fn build_semantic_tree(doc: &Document, layer_scroll: usize) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let total = doc.elements.len();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} objs | {} | {}% | {}",
        doc.preset.label(),
        total,
        doc.tool.name(),
        doc.zoom_pct,
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "DrawBoard Control", &ctl_summary);

    // 1. Drawing tool buttons (10..=16)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), i + 1);
        tree.button(
            NID_TOOL_BASE + (i as u32),
            layout::tool_rect(i),
            &lbl,
            true,
            doc.tool == tool,
        );
    }

    // 2. Toolbar actions & toggles (30..=37)
    tree.button(
        NID_UNDO,
        layout::undo_rect(),
        "Undo",
        !doc.undo_stack.is_empty(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_rect(),
        "Redo",
        !doc.redo_stack.is_empty(),
        false,
    );
    tree.checkbox(NID_GRID, layout::grid_rect(), "Show Grid", doc.show_grid, true);
    tree.checkbox(
        NID_SNAP,
        layout::snap_rect(),
        "Snap to Grid",
        doc.snap_grid,
        true,
    );
    tree.checkbox(
        NID_THEME,
        layout::theme_rect(),
        "Paper Whiteboard",
        doc.canvas_theme == CanvasTheme::Paper,
        true,
    );
    let preset_lbl = format!("Cycle Preset ({})", doc.preset.label());
    tree.button(NID_PRESET, layout::preset_rect(), &preset_lbl, true, false);
    tree.button(NID_SAVE, layout::save_rect(), "Save Scene", true, false);
    tree.button(
        NID_EXPORT_SVG,
        layout::export_svg_rect(),
        "Export SVG",
        true,
        false,
    );

    // 3. Stroke & Fill color swatches (80..=91)
    for i in 0..SWATCH_COUNT {
        let s_lbl = format!("Stroke Color: {}", stroke_color_name(i as u8));
        tree.button(
            NID_STROKE_SWATCH_BASE + (i as u32),
            layout::stroke_swatch_rect(i),
            &s_lbl,
            true,
            doc.active_stroke as usize == i,
        );
        let f_lbl = format!("Fill Color: {}", fill_color_name(i as u8));
        tree.button(
            NID_FILL_SWATCH_BASE + (i as u32),
            layout::fill_swatch_rect(i),
            &f_lbl,
            true,
            doc.active_fill as usize == i,
        );
    }

    // 4. Stroke width & style buttons (40..=45)
    for slot in 0..3usize {
        let w = (slot as u8) + 1;
        let lbl = format!("Stroke Width {}px", w);
        tree.button(
            NID_WIDTH_BASE + (slot as u32),
            layout::width_btn_rect(slot),
            &lbl,
            true,
            doc.active_width == w,
        );
    }
    for (slot, st) in StrokeStyle::ALL.iter().copied().enumerate() {
        let name = match st {
            StrokeStyle::Solid => "Solid",
            StrokeStyle::Dashed => "Dashed",
            StrokeStyle::Sketch => "Sketch",
        };
        let lbl = format!("Stroke Style: {}", name);
        tree.button(
            NID_STYLE_BASE + (slot as u32),
            layout::style_btn_rect(slot),
            &lbl,
            true,
            doc.active_style == st,
        );
    }

    // 5. Element label textbox (60)
    let cur_label = doc
        .selected_element()
        .map(|e| e.label.as_str())
        .unwrap_or("");
    tree.textbox(
        NID_LABEL_INPUT,
        layout::label_input_rect(),
        "Element Label",
        cur_label,
        doc.editing_label,
    );

    // 6. Selected element actions (46..=50)
    let has_sel = doc.selected.is_some();
    tree.button(
        NID_DUP,
        layout::dup_btn_rect(),
        "Duplicate Element",
        has_sel,
        false,
    );
    tree.button(
        NID_DEL,
        layout::del_btn_rect(),
        "Delete Element",
        has_sel,
        false,
    );
    tree.button(
        NID_FRONT,
        layout::front_btn_rect(),
        "Bring to Front",
        has_sel,
        false,
    );
    tree.button(
        NID_BACK,
        layout::back_btn_rect(),
        "Send to Back",
        has_sel,
        false,
    );

    // 7. Layers summary, scroll controls, Clear button, ScrollArea container, and visible layer rows
    let max_scroll = total.saturating_sub(MAX_VISIBLE_LAYERS);
    let scroll = layer_scroll.min(max_scroll);
    let visible = total.saturating_sub(scroll).min(MAX_VISIBLE_LAYERS);

    let layers_val = if total == 0 {
        String::from("0 total")
    } else {
        format!("{} total (rows {}-{})", total, scroll + 1, scroll + visible)
    };
    tree.label_val(
        NID_LAYERS_SUMMARY,
        layout::layers_header_rect(),
        "Layers",
        &layers_val,
    );
    tree.button(
        NID_LAYERS_UP,
        layout::layer_scroll_up_rect(),
        "Scroll Layers Up",
        scroll > 0,
        false,
    );
    tree.button(
        NID_LAYERS_DOWN,
        layout::layer_scroll_down_rect(),
        "Scroll Layers Down",
        scroll + MAX_VISIBLE_LAYERS < total,
        false,
    );
    tree.button(
        NID_CLEAR,
        layout::clear_btn_rect(),
        "Clear Canvas",
        total > 0,
        false,
    );
    tree.scrollarea(
        NID_LAYERS_LIST,
        layout::layers_list_rect(),
        "Layers List",
        &layers_val,
    );

    for row in 0..visible {
        let rev_idx = scroll + row;
        let idx = total - 1 - rev_idx;
        let el = &doc.elements[idx];
        let layer_num = total - rev_idx;
        let lbl = format!("Layer {}: {} {}", layer_num, el.kind.tag(), el.display_title());
        let val = format!(
            "({},{}) {}x{} {}px {}",
            el.x,
            el.y,
            el.w,
            el.h,
            el.stroke_width,
            el.style.label()
        );
        tree.list_item_in(
            NID_LAYER_ROW_BASE + (row as u32),
            NID_LAYERS_LIST,
            layout::layer_row_rect(row),
            &lbl,
            &val,
            doc.selected == Some(el.id),
        );
    }

    // 8. Interactive Vector Canvas (Role::Canvas, CAP_COMMAND | CAP_SCROLL) & Zoom controls
    let canvas_val = if doc.pan_x != 0 || doc.pan_y != 0 {
        format!(
            "{} | {} objs | {} | {} | {}% | pan({},{})",
            doc.preset.label(),
            total,
            doc.tool.name(),
            doc.canvas_theme.name(),
            doc.zoom_pct,
            doc.pan_x,
            doc.pan_y
        )
    } else {
        format!(
            "{} | {} objs | Tool: {} | Theme: {} | Zoom: {}%",
            doc.preset.label(),
            total,
            doc.tool.name(),
            doc.canvas_theme.name(),
            doc.zoom_pct
        )
    };
    tree.canvas(
        NID_CANVAS,
        CANVAS_RECT,
        "Drawing Canvas",
        &canvas_val,
        !doc.editing_label,
    );

    tree.button(
        NID_ZOOM_OUT,
        layout::zoom_out_rect(),
        "Zoom Out",
        doc.zoom_pct > 75,
        false,
    );
    let zoom_val = format!("{}%", doc.zoom_pct);
    tree.push(
        NID_ZOOM_RESET,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
        layout::zoom_label_rect(),
        "Zoom Level",
        &zoom_val,
    );
    tree.button(
        NID_ZOOM_IN,
        layout::zoom_in_rect(),
        "Zoom In",
        doc.zoom_pct < 150,
        false,
    );

    // 9. Status bar readouts (exact mirror of painted status bar)
    let sel_val = match doc.selected_element() {
        Some(el) => format!(
            "{} '{}' ({},{} {}x{}) {}/{} {}px {}",
            el.kind.tag(),
            el.display_title(),
            el.x,
            el.y,
            el.w,
            el.h,
            stroke_color_name(el.stroke_idx),
            fill_color_name(el.fill_idx),
            el.stroke_width,
            el.style.label()
        ),
        None => format!("None (Tool: {}, {} objs)", doc.tool.name(), total),
    };
    tree.label_val(
        NID_SELECTED_INFO,
        layout::status_left_rect(),
        "Selected Element",
        &sel_val,
    );
    tree.label_val(
        NID_STATUS,
        layout::status_right_rect(),
        "Status",
        &doc.status,
    );

    tree
}

fn parse_stroke_idx(arg: &str) -> Option<u8> {
    let s = arg.trim();
    if let Ok(n) = s.parse::<u8>() {
        return (n < SWATCH_COUNT as u8).then_some(n);
    }
    if s.eq_ignore_ascii_case("neutral") || s.eq_ignore_ascii_case("white") {
        Some(0)
    } else if s.eq_ignore_ascii_case("sky") || s.eq_ignore_ascii_case("blue") {
        Some(1)
    } else if s.eq_ignore_ascii_case("emerald") || s.eq_ignore_ascii_case("green") {
        Some(2)
    } else if s.eq_ignore_ascii_case("amber") || s.eq_ignore_ascii_case("yellow") {
        Some(3)
    } else if s.eq_ignore_ascii_case("rose") || s.eq_ignore_ascii_case("red") {
        Some(4)
    } else if s.eq_ignore_ascii_case("violet") || s.eq_ignore_ascii_case("purple") {
        Some(5)
    } else {
        None
    }
}

fn parse_fill_idx(arg: &str) -> Option<u8> {
    let s = arg.trim();
    if let Ok(n) = s.parse::<u8>() {
        return (n < SWATCH_COUNT as u8).then_some(n);
    }
    if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("transparent") {
        Some(0)
    } else if s.eq_ignore_ascii_case("blue") || s.eq_ignore_ascii_case("sky") {
        Some(1)
    } else if s.eq_ignore_ascii_case("emerald") || s.eq_ignore_ascii_case("green") {
        Some(2)
    } else if s.eq_ignore_ascii_case("amber") || s.eq_ignore_ascii_case("yellow") {
        Some(3)
    } else if s.eq_ignore_ascii_case("rose") || s.eq_ignore_ascii_case("red") {
        Some(4)
    } else if s.eq_ignore_ascii_case("violet") || s.eq_ignore_ascii_case("purple") {
        Some(5)
    } else {
        None
    }
}

fn parse_width_val(arg: &str) -> Option<u8> {
    let s = arg.trim();
    let num = s
        .strip_suffix("px")
        .or_else(|| s.strip_suffix("PX"))
        .unwrap_or(s)
        .trim();
    let w = num.parse::<u8>().ok()?;
    (1..=3).contains(&w).then_some(w)
}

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

/// Extract `label=...` from `draw` args, supporting quoted values (`label="API Gate"`)
/// as well as trailing unquoted multi-word labels (`label=API Gate`) when no further `k=v` follows.
fn extract_draw_label(rest: &str) -> Option<&str> {
    let kv_val = parse_kv_arg(rest, "label")?;
    let bytes = rest.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            while i < len && bytes[i] != q {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            continue;
        }
        let k_start = i;
        while i < len && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        if i < len && bytes[i] == b'=' {
            let k = &rest[k_start..i];
            i += 1;
            if i < len && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                while i < len && bytes[i] != q {
                    i += 1;
                }
                if i < len {
                    i += 1;
                }
                if k.eq_ignore_ascii_case("label") {
                    return Some(kv_val);
                }
            } else {
                let v_start = i;
                while i < len && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if k.eq_ignore_ascii_case("label") {
                    let tail = &rest[i..];
                    if !tail.contains('=') {
                        return Some(rest[v_start..].trim_end());
                    }
                    return Some(kv_val);
                }
            }
        }
    }
    Some(kv_val)
}

fn handle_zoom_arg(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "reset") {
        doc.reset_view();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "in") {
        doc.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "out") {
        doc.zoom_out();
        return SemanticOutcome::Ok;
    }
    let clean = s.strip_suffix('%').unwrap_or(s).trim();
    let Some(next) = parse_adjust_delta(clean, doc.zoom_pct, 25, 75, 150) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_zoom(next);
    SemanticOutcome::Ok
}

fn handle_layer_scroll(
    doc: &mut Document,
    layer_scroll: &mut usize,
    raw: &str,
) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.elements.len().saturating_sub(MAX_VISIBLE_LAYERS);
    if verb_eq(s, "up") {
        *layer_scroll = layer_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        *layer_scroll = (*layer_scroll + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        *layer_scroll = layer_scroll.saturating_sub(MAX_VISIBLE_LAYERS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        *layer_scroll = (*layer_scroll + MAX_VISIBLE_LAYERS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        *layer_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        *layer_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, *layer_scroll as i32, 1, 0, max_scroll as i32) {
        *layer_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.set_status(format!("Layers scroll {}/{}", *layer_scroll, max_scroll), false);
    SemanticOutcome::Ok
}

fn handle_canvas_scroll(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "up") {
        doc.pan_by(0, 40);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "down") {
        doc.pan_by(0, -40);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "left") {
        doc.pan_by(40, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") {
        doc.pan_by(-40, 0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.pan_by(0, 120);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.pan_by(0, -120);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "reset") || verb_eq(s, "home") || verb_eq(s, "top") {
        doc.reset_view();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.zoom_in();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.zoom_out();
        return SemanticOutcome::Ok;
    }

    let dx_arg = parse_kv_arg(s, "dx");
    let dy_arg = parse_kv_arg(s, "dy");
    if dx_arg.is_some() || dy_arg.is_some() {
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
        doc.pan_by(dx, dy);
        return SemanticOutcome::Ok;
    }

    if let Some(next_y) = parse_adjust_delta(s, doc.pan_y, 40, -400, 400) {
        let dy = next_y - doc.pan_y;
        doc.pan_by(0, dy);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against DrawBoard state.
pub fn execute_command(
    doc: &mut Document,
    layer_scroll: &mut usize,
    raw: &str,
) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "tool") {
        let (tok, _) = parse_command_line(args);
        let Some(tool) = Tool::from_name(tok) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.tool = tool;
        doc.set_editing_label(false);
        doc.set_status(format!("Tool: {}", tool.name()), false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "draw") {
        let (first_tok, rest_after_first) = parse_command_line(args);
        let (kind_str, kv_args) = if first_tok.contains('=') {
            match parse_kv_arg(args, "kind") {
                Some(k) => (k, args),
                None => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        } else {
            (first_tok, rest_after_first)
        };
        let Some(kind) = ShapeKind::from_name(kind_str) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let Some(x) = parse_kv_arg(kv_args, "x").and_then(|v| v.parse::<i32>().ok()) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let Some(y) = parse_kv_arg(kv_args, "y").and_then(|v| v.parse::<i32>().ok()) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let w = match parse_kv_arg(kv_args, "w") {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None if kind == ShapeKind::Text => 140,
            None => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
        let h = match parse_kv_arg(kv_args, "h") {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None if kind == ShapeKind::Text => 26,
            None => return (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
        let label = extract_draw_label(kv_args);

        let Some(id) = doc.draw_shape(kind, x, y, w, h, label) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        // Apply optional inline style overrides if specified.
        if let Some(el) = doc.elements.iter_mut().find(|e| e.id == id) {
            if let Some(s) = parse_kv_arg(kv_args, "stroke").and_then(parse_stroke_idx) {
                el.stroke_idx = s;
            }
            if let Some(f) = parse_kv_arg(kv_args, "fill").and_then(parse_fill_idx) {
                el.fill_idx = f;
            }
            if let Some(sw) = parse_kv_arg(kv_args, "width").and_then(parse_width_val) {
                el.stroke_width = sw;
            }
            if let Some(st) = parse_kv_arg(kv_args, "style").and_then(StrokeStyle::from_name) {
                el.style = st;
            }
        }
        doc.sync_inspector_from_selected();
        doc.ensure_layer_scroll(layer_scroll);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "move") {
        let dx_arg = parse_kv_arg(args, "dx");
        let dy_arg = parse_kv_arg(args, "dy");
        if dx_arg.is_none() && dy_arg.is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let dx = match dx_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None => 0,
        };
        let dy = match dy_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => n,
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None => 0,
        };
        return if doc.move_selected(dx, dy) {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "resize") {
        let w_arg = parse_kv_arg(args, "w");
        let h_arg = parse_kv_arg(args, "h");
        if w_arg.is_none() && h_arg.is_none() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let new_w = match w_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => Some(n),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None => None,
        };
        let new_h = match h_arg {
            Some(v) => match v.parse::<i32>() {
                Ok(n) => Some(n),
                Err(_) => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            },
            None => None,
        };
        return if doc.resize_selected(new_w, new_h) {
            (SemanticOutcome::Ok, SemanticEffect::None)
        } else {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        };
    }

    if verb_eq(verb, "stroke") {
        let Some(idx) = parse_stroke_idx(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_stroke(idx);
        doc.set_status(format!("Stroke: {}", stroke_color_name(idx)), false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "fill") {
        let Some(idx) = parse_fill_idx(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_fill(idx);
        doc.set_status(format!("Fill: {}", fill_color_name(idx)), false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "width") {
        let Some(w) = parse_width_val(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_width(w);
        doc.set_status(format!("Stroke width {}px", w), false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "style") {
        let Some(st) = StrokeStyle::from_name(args.trim()) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.set_style(st);
        doc.set_status(format!("Style: {}", st.label()), false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "label") {
        let text = unquote_if_wrapped(args);
        if doc.set_selected_label(text) {
            doc.ensure_layer_scroll(layer_scroll);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        doc.set_status("No element to label", false);
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.ensure_layer_scroll(layer_scroll);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.ensure_layer_scroll(layer_scroll);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        if doc.duplicate_selected() {
            doc.ensure_layer_scroll(layer_scroll);
        } else {
            doc.set_status("No element selected to duplicate", false);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        if doc.delete_selected() {
            doc.ensure_layer_scroll(layer_scroll);
        } else {
            doc.set_status("No element selected to delete", false);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "front") {
        if doc.bring_to_front() {
            doc.ensure_layer_scroll(layer_scroll);
        } else {
            doc.set_status("Already at front", false);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "back") {
        if doc.send_to_back() {
            doc.ensure_layer_scroll(layer_scroll);
        } else {
            doc.set_status("Already at back", false);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "clear") {
        doc.clear_all();
        *layer_scroll = 0;
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "grid") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.show_grid = !doc.show_grid;
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.show_grid = true;
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.show_grid = false;
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_status(if doc.show_grid { "Grid ON" } else { "Grid OFF" }, false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "snap") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.snap_grid = !doc.snap_grid;
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.snap_grid = true;
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.snap_grid = false;
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_status(
            if doc.snap_grid { "Snap 20px ON" } else { "Snap OFF" },
            false,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.canvas_theme = doc.canvas_theme.toggle();
        } else if verb_eq(a, "dark") {
            doc.canvas_theme = CanvasTheme::Dark;
        } else if verb_eq(a, "light") || verb_eq(a, "paper") {
            doc.canvas_theme = CanvasTheme::Paper;
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        doc.set_status(
            if doc.canvas_theme == CanvasTheme::Paper {
                "Whiteboard Paper mode"
            } else {
                "Blueprint Dark mode"
            },
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "preset") {
        let a = args.trim();
        let next = if a.is_empty() || verb_eq(a, "next") {
            doc.preset.next()
        } else if let Ok(idx) = a.parse::<usize>() {
            match PresetKind::from_index(idx) {
                Some(p) => p,
                None => return (SemanticOutcome::Unsupported, SemanticEffect::None),
            }
        } else if verb_eq(a, "os") || verb_eq(a, "arch") || verb_eq(a, "os_arch") {
            PresetKind::OsArchitecture
        } else if verb_eq(a, "ci") || verb_eq(a, "ci_flow") || verb_eq(a, "pipeline") {
            PresetKind::CiPipeline
        } else if verb_eq(a, "mind") || verb_eq(a, "mindmap") {
            PresetKind::MindMap
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        doc.load_preset(next, true);
        *layer_scroll = 0;
        doc.ensure_layer_scroll(layer_scroll);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "zoom") {
        return (handle_zoom_arg(doc, args), SemanticEffect::None);
    }

    if verb_eq(verb, "layer.select") {
        let a = args.trim();
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if let Some(id_str) = parse_kv_arg(a, "id") {
            let Ok(target_id) = id_str.parse::<u32>() else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            let Some(el) = doc.elements.iter().find(|e| e.id == target_id) else {
                return (SemanticOutcome::Unsupported, SemanticEffect::None);
            };
            let tag = el.kind.tag();
            let title = String::from(el.display_title());
            doc.select_id(Some(target_id));
            doc.ensure_layer_scroll(layer_scroll);
            doc.set_status(format!("Selected #{} {} '{}'", target_id, tag, title), false);
            return (SemanticOutcome::Ok, SemanticEffect::None);
        }
        let Ok(list_idx) = a.parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        let len = doc.elements.len();
        if list_idx >= len {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let idx = len - 1 - list_idx;
        let id = doc.elements[idx].id;
        let tag = doc.elements[idx].kind.tag();
        let title = String::from(doc.elements[idx].display_title());
        doc.select_id(Some(id));
        doc.ensure_layer_scroll(layer_scroll);
        doc.set_status(format!("Selected layer {}: {} '{}'", list_idx, tag, title), false);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "layer.scroll") {
        return (
            handle_layer_scroll(doc, layer_scroll, args),
            SemanticEffect::None,
        );
    }

    if verb_eq(verb, "save") {
        let data = doc.serialize_scene();
        doc.dirty = false;
        doc.set_status(
            format!(
                "Saved scene.dbd ({} bytes, {} objs)",
                data.len(),
                doc.elements.len()
            ),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::SaveScene);
    }

    if verb_eq(verb, "export_svg") {
        let svg = doc.export_svg();
        doc.set_status(
            format!(
                "Exported diagram.svg ({} bytes, {} objs)",
                svg.len(),
                doc.elements.len()
            ),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::ExportSvg);
    }

    if verb_eq(verb, "help") {
        doc.set_status(
            "Cmds: tool draw move resize stroke fill width style label undo/redo zoom layer.* save export_svg",
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc, *layer_scroll);
        doc.set_status(
            format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len()),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let sel_desc = match doc.selected_element() {
            Some(el) => format!("{}#{} '{}'", el.kind.code(), el.id, el.display_title()),
            None => String::from("none"),
        };
        doc.set_status(
            format!(
                "{} | {} objs | tool:{} | sel:{} | {}% | {}",
                doc.preset.label(),
                doc.elements.len(),
                doc.tool.name(),
                sel_desc,
                doc.zoom_pct,
                doc.canvas_theme.name()
            ),
            true,
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against DrawBoard state and report any OS VFS side-effect.
pub fn handle_semantic_act_with_effect(
    doc: &mut Document,
    layer_scroll: &mut usize,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    // Root App Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, layer_scroll, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Tools 10..=16
    if (NID_TOOL_BASE..NID_TOOL_BASE + (TOOL_COUNT as u32)).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_TOOL_BASE) as usize;
                doc.tool = Tool::from_index(idx);
                doc.set_editing_label(false);
                doc.set_status(format!("Tool: {}", doc.tool.name()), false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Stroke swatches 80..=85
    if (NID_STROKE_SWATCH_BASE..NID_STROKE_SWATCH_BASE + (SWATCH_COUNT as u32)).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_STROKE_SWATCH_BASE) as u8;
                doc.set_stroke(idx);
                doc.set_status(format!("Stroke: {}", stroke_color_name(idx)), false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Fill swatches 86..=91
    if (NID_FILL_SWATCH_BASE..NID_FILL_SWATCH_BASE + (SWATCH_COUNT as u32)).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_FILL_SWATCH_BASE) as u8;
                doc.set_fill(idx);
                doc.set_status(format!("Fill: {}", fill_color_name(idx)), false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Width buttons 40..=42
    if (NID_WIDTH_BASE..NID_WIDTH_BASE + 3).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let w = ((node_id - NID_WIDTH_BASE) as u8) + 1;
                doc.set_width(w);
                doc.set_status(format!("Stroke width {}px", w), false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Style buttons 43..=45
    if (NID_STYLE_BASE..NID_STYLE_BASE + 3).contains(&node_id) {
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let st = StrokeStyle::from_index((node_id - NID_STYLE_BASE) as usize);
                doc.set_style(st);
                doc.set_status(format!("Style: {}", st.label()), false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // Visible layer rows 100..=106
    if (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + (MAX_VISIBLE_LAYERS as u32)).contains(&node_id) {
        if let SemanticAction::Scroll(arg) = action {
            return (
                handle_layer_scroll(doc, layer_scroll, arg),
                SemanticEffect::None,
            );
        }
        let row = (node_id - NID_LAYER_ROW_BASE) as usize;
        let len = doc.elements.len();
        let max_scroll = len.saturating_sub(MAX_VISIBLE_LAYERS);
        let scroll = (*layer_scroll).min(max_scroll);
        let rev_idx = scroll + row;
        if rev_idx >= len {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                let idx = len - 1 - rev_idx;
                let id = doc.elements[idx].id;
                let tag = doc.elements[idx].kind.tag();
                let title = String::from(doc.elements[idx].display_title());
                doc.select_id(Some(id));
                doc.set_status(format!("Selected {} '{}'", tag, title), false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    match node_id {
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                doc.ensure_layer_scroll(layer_scroll);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                doc.ensure_layer_scroll(layer_scroll);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_GRID => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.show_grid = !doc.show_grid;
                doc.set_status(if doc.show_grid { "Grid ON" } else { "Grid OFF" }, false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_SNAP => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.snap_grid = !doc.snap_grid;
                doc.set_status(
                    if doc.snap_grid { "Snap 20px ON" } else { "Snap OFF" },
                    false,
                );
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_THEME => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.canvas_theme = doc.canvas_theme.toggle();
                doc.set_status(
                    if doc.canvas_theme == CanvasTheme::Paper {
                        "Whiteboard Paper mode"
                    } else {
                        "Blueprint Dark mode"
                    },
                    true,
                );
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_PRESET => match action {
            SemanticAction::Invoke => {
                let next = doc.preset.next();
                doc.load_preset(next, true);
                *layer_scroll = 0;
                doc.ensure_layer_scroll(layer_scroll);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                let data = doc.serialize_scene();
                doc.dirty = false;
                doc.set_status(
                    format!(
                        "Saved scene.dbd ({} bytes, {} objs)",
                        data.len(),
                        doc.elements.len()
                    ),
                    true,
                );
                (SemanticOutcome::Ok, SemanticEffect::SaveScene)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_EXPORT_SVG => match action {
            SemanticAction::Invoke => {
                let svg = doc.export_svg();
                doc.set_status(
                    format!(
                        "Exported diagram.svg ({} bytes, {} objs)",
                        svg.len(),
                        doc.elements.len()
                    ),
                    true,
                );
                (SemanticOutcome::Ok, SemanticEffect::ExportSvg)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_DUP => match action {
            SemanticAction::Invoke => {
                if doc.duplicate_selected() {
                    doc.ensure_layer_scroll(layer_scroll);
                } else {
                    doc.set_status("No element selected to duplicate", false);
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_DEL => match action {
            SemanticAction::Invoke => {
                if doc.delete_selected() {
                    doc.ensure_layer_scroll(layer_scroll);
                } else {
                    doc.set_status("No element selected to delete", false);
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_FRONT => match action {
            SemanticAction::Invoke => {
                if doc.bring_to_front() {
                    doc.ensure_layer_scroll(layer_scroll);
                } else {
                    doc.set_status("Already at front", false);
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_BACK => match action {
            SemanticAction::Invoke => {
                if doc.send_to_back() {
                    doc.ensure_layer_scroll(layer_scroll);
                } else {
                    doc.set_status("Already at back", false);
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CLEAR => match action {
            SemanticAction::Invoke => {
                doc.clear_all();
                *layer_scroll = 0;
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LAYERS_LIST => match action {
            SemanticAction::Scroll(arg) => (
                handle_layer_scroll(doc, layer_scroll, arg),
                SemanticEffect::None,
            ),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LAYERS_UP => match action {
            SemanticAction::Invoke => {
                *layer_scroll = layer_scroll.saturating_sub(1);
                doc.set_status("Scrolled layers up", false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => (
                handle_layer_scroll(doc, layer_scroll, arg),
                SemanticEffect::None,
            ),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LAYERS_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = doc.elements.len().saturating_sub(MAX_VISIBLE_LAYERS);
                *layer_scroll = (*layer_scroll + 1).min(max_s);
                doc.set_status("Scrolled layers down", false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Scroll(arg) => (
                handle_layer_scroll(doc, layer_scroll, arg),
                SemanticEffect::None,
            ),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                doc.zoom_out();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(doc, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_RESET => match action {
            SemanticAction::Invoke => {
                doc.reset_view();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_zoom_arg(doc, arg), SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                doc.zoom_in();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_zoom_arg(doc, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LABEL_INPUT => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                if doc.selected.is_none() {
                    if let Some(first) = doc.elements.first() {
                        let id = first.id;
                        doc.select_id(Some(id));
                    }
                }
                if doc.selected.is_some() {
                    doc.set_editing_label(true);
                    doc.ensure_layer_scroll(layer_scroll);
                    doc.set_status("Editing label - type text, Enter to finish", false);
                } else {
                    doc.set_status("No element to label", false);
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(text) => {
                if doc.set_selected_label(text) {
                    doc.ensure_layer_scroll(layer_scroll);
                } else {
                    doc.set_status("No element to label", false);
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_CANVAS => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, layer_scroll, cmd)
            }
            SemanticAction::Scroll(arg) => (handle_canvas_scroll(doc, arg), SemanticEffect::None),
            SemanticAction::Focus => {
                doc.set_editing_label(false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                if doc.quick_insert_for_active_tool() {
                    doc.ensure_layer_scroll(layer_scroll);
                } else {
                    doc.cycle_selection();
                    doc.ensure_layer_scroll(layer_scroll);
                    if let Some(el) = doc.selected_element() {
                        let tag = el.kind.tag();
                        let title = String::from(el.display_title());
                        doc.set_status(format!("Selected {} '{}'", tag, title), false);
                    }
                }
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_SELECTED_INFO | NID_STATUS | NID_LAYERS_SUMMARY => {
            (SemanticOutcome::Unsupported, SemanticEffect::None)
        }
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

/// Pure host-testable semantic action handler.
#[allow(dead_code)]
pub fn handle_semantic_act(
    doc: &mut Document,
    layer_scroll: &mut usize,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(doc, layer_scroll, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        CAP_COMMAND, CAP_SCROLL, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE,
        ST_SELECTED,
    };
    use crate::engine::{PresetKind, ShapeKind};
    use crate::layout::{WIN_H, WIN_W};

    /// Strict zero-dependency JSON syntax validator for schema verification.
    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => {
                                    return Err(format!("bad escape {:?} at {}", other, self.i))
                                }
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_v3_across_default_and_alternate_states() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);

        // 1. Default state (OS Arch, Dark)
        let t_default = build_semantic_tree(&doc, scroll);
        t_default.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_default.len(), 57);

        let ctl = t_default.find(NID_APP_CTL).unwrap();
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DrawBoard Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        let canvas = t_default.find(NID_CANVAS).unwrap();
        assert_eq!(canvas.role, Role::Canvas);
        assert_ne!(canvas.states & CAP_COMMAND, 0);
        assert_ne!(canvas.states & CAP_SCROLL, 0);

        let zoom = t_default.find(NID_ZOOM_RESET).unwrap();
        assert_eq!(zoom.role, Role::Slider);
        assert_ne!(zoom.states & CAP_ADJUST, 0);
        assert_eq!(zoom.value, "100%");

        let layers = t_default.find(NID_LAYERS_LIST).unwrap();
        assert_eq!(layers.role, Role::ScrollArea);
        assert_ne!(layers.states & CAP_SCROLL, 0);
        assert_eq!(
            t_default.find(NID_LAYER_ROW_BASE).unwrap().parent_id,
            NID_LAYERS_LIST
        );

        // All interactive labels must be unique
        let mut labels: Vec<&str> = Vec::new();
        for n in t_default.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive label: '{}'",
                    n.label
                );
                labels.push(n.label.as_str());
            }
        }
        assert!(t_default
            .find(NID_STATUS)
            .unwrap()
            .value
            .contains("OS Architecture"));
        assert!(t_default
            .find(NID_SELECTED_INFO)
            .unwrap()
            .value
            .contains("uitk Client"));

        // 2. Alternate state: CI Pipeline + Paper + Label focused + zoomed
        doc.load_preset(PresetKind::CiPipeline, true);
        doc.canvas_theme = CanvasTheme::Paper;
        doc.set_editing_label(true);
        doc.zoom_in();
        doc.ensure_layer_scroll(&mut scroll);
        let t_alt = build_semantic_tree(&doc, scroll);
        t_alt.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t_default.fingerprint(), t_alt.fingerprint());
        assert_ne!(t_alt.find(NID_THEME).unwrap().states & ST_CHECKED, 0);
        assert_ne!(t_alt.find(NID_LABEL_INPUT).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(t_alt.find(NID_LABEL_INPUT).unwrap().value, "cargo test");
        assert_eq!(t_alt.find(NID_ZOOM_RESET).unwrap().value, "125%");

        // 3. MindMap state
        doc.load_preset(PresetKind::MindMap, true);
        scroll = 0;
        let t_mind = build_semantic_tree(&doc, scroll);
        t_mind.assert_valid_v3(WIN_W as i32, WIN_H as i32);

        // 4. Empty cleared canvas state
        doc.clear_all();
        scroll = 0;
        let t_empty = build_semantic_tree(&doc, scroll);
        t_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_empty.len(), 50);
        assert!(t_empty.find(NID_LAYER_ROW_BASE).is_none());
    }

    #[test]
    fn semantic_actions_invoke_toggle_select_setvalue_focus_adjust_scroll_and_not_found() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);

        // Invoke: Cycle Preset
        assert_eq!(doc.preset, PresetKind::OsArchitecture);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_PRESET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetKind::CiPipeline);

        // Toggle: Paper Whiteboard + Show Grid + Snap to Grid
        assert_eq!(doc.canvas_theme, CanvasTheme::Dark);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_THEME, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.canvas_theme, CanvasTheme::Paper);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_GRID, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_grid);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_SNAP, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!doc.snap_grid);

        // Focus + SetValue on Element Label textbox
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_LABEL_INPUT,
                SemanticAction::Focus
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.editing_label);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_LABEL_INPUT,
                SemanticAction::SetValue("CI Build Gate")
            ),
            SemanticOutcome::Ok
        );
        assert!(!doc.editing_label);
        assert_eq!(doc.selected_element().unwrap().label, "CI Build Gate");

        // Select: layer row, stroke swatch, fill swatch, width, style
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_LAYER_ROW_BASE,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_STROKE_SWATCH_BASE + 4,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().stroke_idx, 4);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_FILL_SWATCH_BASE + 2,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().fill_idx, 2);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_WIDTH_BASE + 2,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().stroke_width, 3);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_STYLE_BASE + 1,
                SemanticAction::Select
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().style, StrokeStyle::Dashed);

        // Zero-coordinate shape creation via Tool Select + Canvas Invoke
        let count_before = doc.elements.len();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_TOOL_BASE + 3,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::Diamond);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_CANVAS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), count_before + 1);
        assert_eq!(doc.selected_element().unwrap().kind, ShapeKind::Diamond);

        // Zoom in / Adjust / SetValue / reset
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_ZOOM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 125);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_ZOOM_RESET,
                SemanticAction::Adjust("+25")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 150);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_ZOOM_RESET,
                SemanticAction::Adjust("=85%")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 85);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_ZOOM_RESET,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 100);

        // Scroll on NID_CANVAS (pan & zoom)
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Scroll("down")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.pan_y, -40);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Scroll("dx=30 dy=15")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.pan_x, doc.pan_y), (30, -25));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Scroll("reset")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!((doc.pan_x, doc.pan_y, doc.zoom_pct), (0, 0, 100));

        // Scroll on NID_LAYERS_LIST
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_LAYERS_LIST,
                SemanticAction::Scroll("bottom")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(scroll, doc.elements.len().saturating_sub(MAX_VISIBLE_LAYERS));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_LAYERS_LIST,
                SemanticAction::Scroll("top")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(scroll, 0);

        // Export SVG / Save effects
        let (out_svg, eff_svg) = handle_semantic_act_with_effect(
            &mut doc,
            &mut scroll,
            NID_EXPORT_SVG,
            SemanticAction::Invoke,
        );
        assert_eq!(out_svg, SemanticOutcome::Ok);
        assert_eq!(eff_svg, SemanticEffect::ExportSvg);
        assert!(doc.status.contains("diagram.svg"));

        let (out_save, eff_save) =
            handle_semantic_act_with_effect(&mut doc, &mut scroll, NID_SAVE, SemanticAction::Invoke);
        assert_eq!(out_save, SemanticOutcome::Ok);
        assert_eq!(eff_save, SemanticEffect::SaveScene);

        // Unsupported action on existing node & NotFound on unknown ID 999999
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_UNDO,
                SemanticAction::SetValue("bad")
            ),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        // Final tree stays completely valid v3 after all mutations
        let t_final = build_semantic_tree(&doc, scroll);
        t_final.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t_final.find(NID_TOOL_BASE).unwrap().states & ST_SELECTED, 0);
    }

    #[test]
    fn v3_commands_control_full_drawboard_workflow_on_ctl_and_canvas() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);

        // Clear canvas via NID_APP_CTL SetValue fallback
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::SetValue("clear")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.elements.is_empty());

        // Tool selection via NID_APP_CTL Command
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("tool diamond")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::Diamond);

        // Draw shapes directly via NID_CANVAS Command and NID_APP_CTL Command (no pixel drag!)
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("draw rect x=60 y=80 w=160 h=70 label=\"API Gateway\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), 1);
        let box_el = doc.selected_element().unwrap();
        assert_eq!(box_el.kind, ShapeKind::Rect);
        assert_eq!((box_el.x, box_el.y, box_el.w, box_el.h), (60, 80, 160, 70));
        assert_eq!(box_el.label, "API Gateway");

        // Move and resize selected shape
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("move dx=40 dy=-20")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            (
                doc.selected_element().unwrap().x,
                doc.selected_element().unwrap().y
            ),
            (100, 60)
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("resize w=200 h=90")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            (
                doc.selected_element().unwrap().w,
                doc.selected_element().unwrap().h
            ),
            (200, 90)
        );

        // Style commands: stroke, fill, width, style, label
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("stroke 4")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("fill 3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("width 3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("style dash")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("label Core Router")
            ),
            SemanticOutcome::Ok
        );
        let styled = doc.selected_element().unwrap();
        assert_eq!(styled.stroke_idx, 4);
        assert_eq!(styled.fill_idx, 3);
        assert_eq!(styled.stroke_width, 3);
        assert_eq!(styled.style, StrokeStyle::Dashed);
        assert_eq!(styled.label, "Core Router");

        // Draw arrow (negative dy supported!), ellipse, diamond, line, text
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("draw arrow x=300 y=105 w=80 h=-30 label=RPC")
            ),
            SemanticOutcome::Ok
        );
        let arr = doc.selected_element().unwrap();
        assert_eq!(arr.kind, ShapeKind::Arrow);
        assert_eq!((arr.x, arr.y, arr.w, arr.h), (300, 105, 80, -30));
        assert_eq!(arr.label, "RPC");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("draw ellipse x=380 y=40 w=140 h=70 label=State Store")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().label, "State Store");

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("draw diamond x=200 y=180 w=110 h=90 label=Gate")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().kind, ShapeKind::Diamond);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("draw line x=100 y=220 w=100 h=0 label=link")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().kind, ShapeKind::Line);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_CANVAS,
                SemanticAction::Command("draw text x=60 y=16 w=200 h=28 label=\"System Diagram\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), 6);

        // Duplicate, back, front, delete, undo, redo
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("duplicate")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), 7);
        let dup_id = doc.selected.unwrap();
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("back")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements[0].id, dup_id);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("front")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.last().unwrap().id, dup_id);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("delete")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), 6);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("undo")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), 7);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("redo")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), 6);

        // Grid, snap, theme, zoom
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("grid off")
            ),
            SemanticOutcome::Ok
        );
        assert!(!doc.show_grid);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("grid toggle")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.show_grid);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("snap off")
            ),
            SemanticOutcome::Ok
        );
        assert!(!doc.snap_grid);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("snap on")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.snap_grid);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("theme light")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.canvas_theme, CanvasTheme::Paper);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("theme toggle")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.canvas_theme, CanvasTheme::Dark);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("zoom in")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 125);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("zoom out")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 100);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("zoom +25")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 125);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("zoom -50")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 75);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("zoom =140")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 140);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("zoom reset")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 100);

        // Preset switching (index & next), layer.select, layer.scroll
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("preset 2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetKind::MindMap);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("preset next")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.preset, PresetKind::OsArchitecture);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("layer.scroll bottom")
            ),
            SemanticOutcome::Ok
        );
        assert!(scroll > 0);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("layer.scroll up")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("layer.select 0")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected, Some(doc.elements.last().unwrap().id));
        assert_eq!(scroll, 0);

        // Save, export_svg, help, schema, status
        let (out_save, eff_save) = handle_semantic_act_with_effect(
            &mut doc,
            &mut scroll,
            NID_APP_CTL,
            SemanticAction::Command("save"),
        );
        assert_eq!((out_save, eff_save), (SemanticOutcome::Ok, SemanticEffect::SaveScene));
        let (out_svg, eff_svg) = handle_semantic_act_with_effect(
            &mut doc,
            &mut scroll,
            NID_APP_CTL,
            SemanticAction::Command("export_svg"),
        );
        assert_eq!((out_svg, eff_svg), (SemanticOutcome::Ok, SemanticEffect::ExportSvg));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("help")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("draw"));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("schema")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_APP_CTL,
                SemanticAction::Command("status")
            ),
            SemanticOutcome::Ok
        );
        assert!(doc.status.contains("OS Arch"));

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_cmd",
            "tool laser",
            "draw rect x=10 y=20",
            "stroke 9",
            "fill 9",
            "width 5",
            "style dotted",
            "preset 99",
            "zoom bogus",
            "layer.select 999",
            "layer.scroll sideways",
        ] {
            assert_eq!(
                handle_semantic_act(
                    &mut doc,
                    &mut scroll,
                    NID_APP_CTL,
                    SemanticAction::Command(bad)
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command {:?}",
                bad
            );
        }

        let final_tree = build_semantic_tree(&doc, scroll);
        final_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);
        let mut logger = SemanticLogger::new("drawboard");
        let tree = build_semantic_tree(&doc, scroll);

        // SetValue on NID_APP_CTL maps to Command and logs as LogKind::Cmd.
        let out = dispatch_action_logged(
            NID_APP_CTL,
            42,
            Some(SemanticAction::SetValue(
                "draw rect x=20 y=20 w=100 h=50 label=LoggedBox",
            )),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut scroll, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().verb, "command");
        assert_eq!(logger.last().unwrap().target, "DrawBoard Control");
        assert_eq!(doc.selected_element().unwrap().label, "LoggedBox");

        // Verify strict ring bound (<= 64), 500ms coalescing, and zero secret leaks.
        assert_logger_bounded_and_redacted(&mut logger);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);

        let json = schema_json(&doc, scroll);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce strictly valid JSON");
        assert!(json.contains("\"app_id\":\"drawboard\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_doc, default_scroll)"
        );
    }

    #[test]
    fn layer_scroll_controls_and_auto_scroll_keep_selection_visible() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        // Initial selection is 'uitk Client' (index 1 of 11 -> rev_idx 9)
        doc.ensure_layer_scroll(&mut scroll);
        assert!(scroll > 0);
        let tree = build_semantic_tree(&doc, scroll);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let selected_rows = tree
            .nodes()
            .iter()
            .filter(|n| {
                (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + (MAX_VISIBLE_LAYERS as u32))
                    .contains(&n.id)
                    && (n.states & ST_SELECTED) != 0
            })
            .count();
        assert_eq!(
            selected_rows, 1,
            "selected element must appear in visible layer rows"
        );

        // Scroll up and down via semantic controls
        let prev_scroll = scroll;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_LAYERS_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(scroll, prev_scroll - 1);
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut scroll,
                NID_LAYERS_DOWN,
                SemanticAction::Invoke
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(scroll, prev_scroll);
    }
}
