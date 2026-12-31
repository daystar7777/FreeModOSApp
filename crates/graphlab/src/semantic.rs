//! GraphLab OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router.
//!
//! Exposes 63 bounded semantic nodes (`<= 120` max, `NID_APP_CTL = 1` + 58 labeled
//! interactive controls including `Role::Slider` and `Role::Canvas` + 4 live calculus/status
//! readouts) with unique non-zero IDs and strictly pairwise non-overlapping in-bounds `Rect`s.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role, SemanticAction,
    SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE,
    ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::fixed::{fmt_q16, fmt_q16_compact, parse_q16, HALF, ONE, PI, Q16, TWO_PI};
use crate::layout::{
    self, APP_CONTROL_RECT, CARD_DERIV_RECT, CARD_INTEGRAL_RECT, CARD_POINTS_RECT, EXPR_SLOTS,
    PARAM_COUNT, PLOT_CARD_RECT, PRESET_COUNT, STATUS_RECT,
};
use crate::model::{
    now_ms, CoordMode, FocusField, GraphDocument, PARAM_MAX, PARAM_MIN, PARAM_NAMES, PARAM_STEP,
    PRESET_NAMES,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` is reserved)
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_PATH_INPUT: u32 = 12;
pub const NID_EXPORT_SVG: u32 = 13;
pub const NID_EXPORT_PNG: u32 = 14;
pub const NID_EXPORT_PDF: u32 = 15;
pub const NID_UNDO: u32 = 16;
pub const NID_REDO: u32 = 17;
pub const NID_MODE_CART: u32 = 18;
pub const NID_MODE_POLAR: u32 = 19;
pub const NID_GRID: u32 = 20;
pub const NID_AXES: u32 = 21;
pub const NID_TANGENT: u32 = 22;
pub const NID_INTEGRAL: u32 = 23;
pub const NID_POINTS: u32 = 24;
pub const NID_RESET_VIEW: u32 = 25;

pub const NID_PRESET_BASE: u32 = 30; // 30..=33 (4 presets)

pub const NID_EXPR_VIS_BASE: u32 = 40; // 40..=43 (4 visibility checkboxes)
pub const NID_EXPR_SEL_BASE: u32 = 44; // 44..=47 (4 active-fn selectors)
pub const NID_EXPR_INPUT_BASE: u32 = 48; // 48..=51 (4 expression textboxes)

pub const NID_PARAM_DEC_BASE: u32 = 54; // 54..=56 (a-, b-, c-)
pub const NID_PARAM_VAL_BASE: u32 = 58; // 58..=60 (a, b, c Role::Slider controls)
pub const NID_PARAM_INC_BASE: u32 = 62; // 62..=64 (a+, b+, c+)

pub const NID_TRACE_DEC: u32 = 66;
pub const NID_TRACE_VAL: u32 = 67; // Role::Slider control
pub const NID_TRACE_INC: u32 = 68;

pub const NID_INT_A_DEC: u32 = 70;
pub const NID_INT_A_INC: u32 = 71;
pub const NID_INT_BOUNDS: u32 = 72;
pub const NID_INT_B_DEC: u32 = 73;
pub const NID_INT_B_INC: u32 = 74;

pub const NID_PAN_LEFT: u32 = 80;
pub const NID_PAN_RIGHT: u32 = 81;
pub const NID_PAN_UP: u32 = 82;
pub const NID_PAN_DOWN: u32 = 83;
pub const NID_ZOOM_OUT: u32 = 84;
pub const NID_ZOOM_IN: u32 = 85;
pub const NID_VIEW_HOME: u32 = 86;
pub const NID_VIEW_FIT: u32 = 87;

pub const NID_CANVAS: u32 = 90; // Role::Canvas
pub const NID_CARD_DERIV: u32 = 91;
pub const NID_CARD_INTEGRAL: u32 = 92;
pub const NID_CARD_POINTS: u32 = 93;
pub const NID_STATUS: u32 = 94;

/// Complete declarative Semantic Control v3 command surface for GraphLab.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "expr",
        args: "slot=<1..4> text=<EXPR>",
        summary: "Set function expression f1..f4",
    },
    CommandSpec {
        verb: "show",
        args: "slot=<1..4> <on|off|toggle>",
        summary: "Toggle or set function slot visibility",
    },
    CommandSpec {
        verb: "active",
        args: "<1..4>",
        summary: "Select active function slot for calculus",
    },
    CommandSpec {
        verb: "param",
        args: "<a|b|c> <VAL|+D|-D|inc|dec|min|max>",
        summary: "Set or adjust parameter slider a, b, or c",
    },
    CommandSpec {
        verb: "trace",
        args: "<VAL|+D|-D|inc|dec|min|max>",
        summary: "Move calculus trace cursor x0 or t0",
    },
    CommandSpec {
        verb: "integral",
        args: "a=<VAL> b=<VAL>",
        summary: "Set definite integral bounds [a, b]",
    },
    CommandSpec {
        verb: "mode",
        args: "<cartesian|polar|toggle>",
        summary: "Switch Cartesian y=f(x) or Polar r=f(t)",
    },
    CommandSpec {
        verb: "preset",
        args: "<0..3|next>",
        summary: "Load curated calculus showcase preset",
    },
    CommandSpec {
        verb: "pan",
        args: "<left|right|up|down>",
        summary: "Pan graph viewport in direction",
    },
    CommandSpec {
        verb: "zoom",
        args: "<in|out|reset|fit>",
        summary: "Zoom viewport in, out, 1:1, or auto-fit",
    },
    CommandSpec {
        verb: "view",
        args: "xmin=<V> xmax=<V> ymin=<V> ymax=<V>",
        summary: "Set explicit viewport axis bounds",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle coordinate grid lines",
    },
    CommandSpec {
        verb: "axes",
        args: "<on|off|toggle>",
        summary: "Toggle coordinate axes",
    },
    CommandSpec {
        verb: "tangent",
        args: "<on|off|toggle>",
        summary: "Toggle tangent line overlay f'(x0)",
    },
    CommandSpec {
        verb: "shade",
        args: "<on|off|toggle>",
        summary: "Toggle definite integral shading",
    },
    CommandSpec {
        verb: "points",
        args: "<on|off|toggle>",
        summary: "Toggle roots, extrema & intersection markers",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last document edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone document edit",
    },
    CommandSpec {
        verb: "path",
        args: "<FILE>",
        summary: "Set .graph.json workspace file path",
    },
    CommandSpec {
        verb: "save",
        args: "[path=<FILE>]",
        summary: "Save workspace to .graph.json",
    },
    CommandSpec {
        verb: "load",
        args: "[path=<FILE>]",
        summary: "Load workspace from .graph.json",
    },
    CommandSpec {
        verb: "export",
        args: "<svg|png|pdf>",
        summary: "Export plot to SVG, PNG, or A4 PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Report expressions, calculus & viewport status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for GraphLab.
pub fn schema_json(doc: &GraphDocument) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("graphlab", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

pub fn build_semantic_tree(doc: &GraphDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let vname = doc.mode.var_name();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | f{}={} | a={} b={} c={} | {}0={}",
        doc.mode.short_label(),
        doc.active_fn + 1,
        doc.slots[doc.active_fn].text,
        fmt_q16_compact(doc.params[0]),
        fmt_q16_compact(doc.params[1]),
        fmt_q16_compact(doc.params[2]),
        vname,
        fmt_q16_compact(doc.trace_x),
    );
    tree.app_control(APP_CONTROL_RECT, "GraphLab Control", &ctl_summary);

    // 1. Top Toolbar (16 interactive controls)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Workspace (.graph.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Workspace (.graph.json)", true, false);
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Workspace File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Vector SVG (/home/graph.svg)", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export High-Res PNG (/home/graph.png)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 Worksheet PDF (/home/graph_sheet.pdf)", true, false);
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(
        NID_MODE_CART,
        layout::mode_cart_rect(),
        "Cartesian Mode y=f(x)",
        true,
        doc.mode == CoordMode::Cartesian,
    );
    tree.button(
        NID_MODE_POLAR,
        layout::mode_polar_rect(),
        "Polar Mode r=f(t)",
        true,
        doc.mode == CoordMode::Polar,
    );
    tree.checkbox(NID_GRID, layout::grid_toggle_rect(), "Toggle Grid", doc.show_grid, true);
    tree.checkbox(NID_AXES, layout::axes_toggle_rect(), "Toggle Axes", doc.show_axes, true);
    tree.checkbox(NID_TANGENT, layout::tangent_toggle_rect(), "Toggle Tangent Line f'(x0)", doc.show_tangent, true);
    tree.checkbox(NID_INTEGRAL, layout::integral_toggle_rect(), "Toggle Integral Shade", doc.show_integral, true);
    tree.checkbox(NID_POINTS, layout::points_toggle_rect(), "Toggle Key Points", doc.show_points, true);
    tree.button(NID_RESET_VIEW, layout::reset_view_rect(), "Reset Viewport", true, false);

    // 2. Presets (4 interactive controls)
    for i in 0..PRESET_COUNT {
        let lbl = format!("Preset: {}", PRESET_NAMES[i]);
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            true,
            doc.preset_idx == Some(i),
        );
    }

    // 3. Expression Slots (4 x 3 = 12 interactive controls)
    for i in 0..EXPR_SLOTS {
        let slot = &doc.slots[i];
        tree.checkbox(
            NID_EXPR_VIS_BASE + i as u32,
            layout::expr_vis_rect(i),
            &format!("Toggle f{} Visibility", i + 1),
            slot.visible,
            true,
        );
        tree.button(
            NID_EXPR_SEL_BASE + i as u32,
            layout::expr_sel_rect(i),
            &format!("Select f{} for Calculus", i + 1),
            true,
            doc.active_fn == i,
        );
        tree.textbox(
            NID_EXPR_INPUT_BASE + i as u32,
            layout::expr_input_rect(i),
            &format!("Expression f{}({})", i + 1, vname),
            &slot.text,
            doc.focus == FocusField::Expr(i),
        );
    }

    // 4. Parameter Sliders a, b, c (3 x 3 = 9 interactive controls; central tracks are Role::Slider)
    for i in 0..PARAM_COUNT {
        let pname = PARAM_NAMES[i];
        let val_s = fmt_q16(doc.params[i], 2);
        tree.button(
            NID_PARAM_DEC_BASE + i as u32,
            layout::param_dec_rect(i),
            &format!("Decrease Parameter {pname}"),
            true,
            false,
        );
        tree.push(
            NID_PARAM_VAL_BASE + i as u32,
            Role::Slider,
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
            layout::param_slider_rect(i),
            &format!("Parameter {pname}"),
            &val_s,
        );
        tree.button(
            NID_PARAM_INC_BASE + i as u32,
            layout::param_inc_rect(i),
            &format!("Increase Parameter {pname}"),
            true,
            false,
        );
    }

    // 5. Trace & Integral Controls (8 interactive controls; Trace cursor is Role::Slider)
    tree.button(NID_TRACE_DEC, layout::trace_dec_rect(), &format!("Decrease Trace {vname}0"), true, false);
    tree.push(
        NID_TRACE_VAL,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        layout::trace_slider_rect(),
        &format!("Trace Cursor {vname}0"),
        &fmt_q16(doc.trace_x, 2),
    );
    tree.button(NID_TRACE_INC, layout::trace_inc_rect(), &format!("Increase Trace {vname}0"), true, false);

    tree.button(NID_INT_A_DEC, layout::int_a_dec_rect(), "Decrease Integral Lower Bound a", true, false);
    tree.button(NID_INT_A_INC, layout::int_a_inc_rect(), "Increase Integral Lower Bound a", true, false);
    tree.push(
        NID_INT_BOUNDS,
        Role::Textbox,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SET_VALUE | CAP_ADJUST,
        layout::int_bounds_rect(),
        "Integral Bounds [a, b]",
        &format!("{},{}", fmt_q16(doc.int_a, 2), fmt_q16(doc.int_b, 2)),
    );
    tree.button(NID_INT_B_DEC, layout::int_b_dec_rect(), "Decrease Integral Upper Bound b", true, false);
    tree.button(NID_INT_B_INC, layout::int_b_inc_rect(), "Increase Integral Upper Bound b", true, false);

    // 6. Viewport Nav Strip (8 interactive controls)
    tree.button(NID_PAN_LEFT, layout::pan_left_rect(), "Pan Left", true, false);
    tree.button(NID_PAN_RIGHT, layout::pan_right_rect(), "Pan Right", true, false);
    tree.button(NID_PAN_UP, layout::pan_up_rect(), "Pan Up", true, false);
    tree.button(NID_PAN_DOWN, layout::pan_down_rect(), "Pan Down", true, false);
    tree.button(NID_ZOOM_OUT, layout::zoom_out_rect(), "Zoom Out (-)", true, false);
    tree.button(NID_ZOOM_IN, layout::zoom_in_rect(), "Zoom In (+)", true, false);
    tree.button(NID_VIEW_HOME, layout::view_home_rect(), "Home 1:1 View", true, false);
    tree.button(NID_VIEW_FIT, layout::view_fit_rect(), "Auto-Fit Y Range", true, false);

    // 7. Interactive Plot Canvas (Role::Canvas with CAP_COMMAND | CAP_SCROLL | CAP_ADJUST | CAP_SET_VALUE)
    let canvas_val = format!(
        "{} X:[{},{}] Y:[{},{}]",
        doc.mode.short_label(),
        fmt_q16_compact(doc.x_min),
        fmt_q16_compact(doc.x_max),
        fmt_q16_compact(doc.y_min),
        fmt_q16_compact(doc.y_max),
    );
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_COMMAND
            | CAP_SCROLL
            | CAP_ADJUST
            | CAP_SET_VALUE,
        PLOT_CARD_RECT,
        "GraphLab Plot Canvas",
        &canvas_val,
    );

    // 8. Live Read-Only Calculus & Status Readouts (4 labels)
    let y_s = doc.analysis.trace_y.map(|v| fmt_q16(v, 3)).unwrap_or_else(|| String::from("undef"));
    let d_s = doc.analysis.trace_deriv.map(|v| fmt_q16(v, 3)).unwrap_or_else(|| String::from("undef"));
    tree.label_val(
        NID_CARD_DERIV,
        CARD_DERIV_RECT,
        "Derivative & Trace",
        &format!("f{}({}0={})={} f'={}", doc.active_fn + 1, vname, fmt_q16(doc.trace_x, 2), y_s, d_s),
    );

    let int_s = doc.analysis.integral.map(|v| fmt_q16(v, 3)).unwrap_or_else(|| String::from("undef"));
    tree.label_val(
        NID_CARD_INTEGRAL,
        CARD_INTEGRAL_RECT,
        "Definite Integral",
        &format!("Int[{},{}]={}", fmt_q16(doc.int_a, 2), fmt_q16(doc.int_b, 2), int_s),
    );

    let roots_s: Vec<String> = doc.analysis.roots.iter().take(3).map(|p| fmt_q16(p.x, 2)).collect();
    tree.label_val(
        NID_CARD_POINTS,
        CARD_POINTS_RECT,
        "Key Points",
        &format!(
            "R:{} E:{} I:{} [{}]",
            doc.analysis.roots.len(),
            doc.analysis.extrema.len(),
            doc.analysis.intersections.len(),
            roots_s.join(",")
        ),
    );

    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Pure Q16.16 integer slider adjustment parser (`inc`, `dec`, `min`, `max`, `+D`, `-D`, `=V`, `V`).
fn adjust_q16(raw: &str, current: Q16, step: Q16, lo: Q16, hi: Q16) -> Option<Q16> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if s.eq_ignore_ascii_case("inc") {
        return Some(current.saturating_add(step).clamp(lo, hi));
    }
    if s.eq_ignore_ascii_case("dec") {
        return Some(current.saturating_sub(step).clamp(lo, hi));
    }
    if s.eq_ignore_ascii_case("min") {
        return Some(lo);
    }
    if s.eq_ignore_ascii_case("max") {
        return Some(hi);
    }
    if let Some(rest) = s.strip_prefix('=') {
        return parse_q16(rest).map(|v| v.clamp(lo, hi));
    }
    if let Some(rest) = s.strip_prefix('+') {
        return parse_q16(rest).map(|d| current.saturating_add(d).clamp(lo, hi));
    }
    if let Some(rest) = s.strip_prefix('-') {
        return parse_q16(rest).map(|d| current.saturating_sub(d).clamp(lo, hi));
    }
    parse_q16(s).map(|v| v.clamp(lo, hi))
}

fn apply_canvas_scroll(doc: &mut GraphDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if let (Some(dx_s), Some(dy_s)) = (parse_kv_arg(s, "dx"), parse_kv_arg(s, "dy")) {
        if let (Ok(dx), Ok(dy)) = (dx_s.parse::<i64>(), dy_s.parse::<i64>()) {
            doc.pan(dx, dy, 10);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }
    match s.to_ascii_lowercase().as_str() {
        "left" => {
            doc.pan(-1, 0, 5);
            SemanticOutcome::Ok
        }
        "right" => {
            doc.pan(1, 0, 5);
            SemanticOutcome::Ok
        }
        "up" => {
            doc.pan(0, 1, 5);
            SemanticOutcome::Ok
        }
        "down" => {
            doc.pan(0, -1, 5);
            SemanticOutcome::Ok
        }
        "in" | "zoom_in" | "inc" | "+1" => {
            doc.zoom(true);
            SemanticOutcome::Ok
        }
        "out" | "zoom_out" | "dec" | "-1" => {
            doc.zoom(false);
            SemanticOutcome::Ok
        }
        "reset" | "home" => {
            doc.reset_view();
            SemanticOutcome::Ok
        }
        "fit" => {
            doc.fit_view_y();
            SemanticOutcome::Ok
        }
        _ => SemanticOutcome::Unsupported,
    }
}

fn apply_bool_toggle(flag: bool, arg: &str) -> Option<bool> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "" | "toggle" => Some(!flag),
        "on" | "true" | "1" => Some(true),
        "off" | "false" | "0" => Some(false),
        _ => None,
    }
}

fn parse_slot_idx(s: &str) -> Option<usize> {
    let clean = s
        .trim()
        .strip_prefix('f')
        .or_else(|| s.trim().strip_prefix('F'))
        .unwrap_or(s.trim());
    let n = clean.parse::<usize>().ok()?;
    if (1..=EXPR_SLOTS).contains(&n) {
        Some(n - 1)
    } else {
        None
    }
}

fn execute_command<F: FsBackend>(
    doc: &mut GraphDocument,
    fs: &mut F,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "expr") {
        let slot_idx = if let Some(s) = parse_kv_arg(args, "slot") {
            match parse_slot_idx(s) {
                Some(i) => i,
                None => return SemanticOutcome::Unsupported,
            }
        } else {
            let (tok, _) = parse_command_line(args);
            match parse_slot_idx(tok) {
                Some(i) => i,
                None => doc.active_fn,
            }
        };
        let text = if let Some(t) = parse_kv_arg(args, "text") {
            t
        } else {
            let (tok, rest) = parse_command_line(args);
            if parse_slot_idx(tok).is_some() {
                rest.trim().trim_matches('"').trim_matches('\'')
            } else {
                args.trim().trim_matches('"').trim_matches('\'')
            }
        };
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_expr(slot_idx, text);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "expr", &format!("f{}", slot_idx + 1), text);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "show") {
        let slot_str = parse_kv_arg(args, "slot");
        let (slot_idx, mode_arg) = if let Some(s) = slot_str {
            let Some(i) = parse_slot_idx(s) else {
                return SemanticOutcome::Unsupported;
            };
            let rest = args
                .split_whitespace()
                .find(|tok| !tok.to_ascii_lowercase().starts_with("slot="))
                .unwrap_or("toggle");
            (i, rest)
        } else {
            let (tok, rest) = parse_command_line(args);
            let Some(i) = parse_slot_idx(tok) else {
                return SemanticOutcome::Unsupported;
            };
            (i, rest)
        };
        let Some(next) = apply_bool_toggle(doc.slots[slot_idx].visible, mode_arg) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.slots[slot_idx].visible != next {
            doc.toggle_expr_visible(slot_idx);
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "show",
            &format!("f{}", slot_idx + 1),
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "active") {
        let Some(idx) = parse_slot_idx(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_active_fn(idx);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "active", &format!("f{}", idx + 1), "selected");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "param") {
        let (pname, val_s) = parse_command_line(args);
        let idx = match pname.to_ascii_lowercase().as_str() {
            "a" | "0" => Some(0usize),
            "b" | "1" => Some(1usize),
            "c" | "2" => Some(2usize),
            _ => None,
        };
        let Some(i) = idx else {
            return SemanticOutcome::Unsupported;
        };
        let Some(val) = adjust_q16(val_s, doc.params[i], PARAM_STEP, PARAM_MIN, PARAM_MAX) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_param(i, val, true);
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "param",
            PARAM_NAMES[i],
            &fmt_q16(val, 2),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "trace") {
        let (lo, hi) = if doc.mode == CoordMode::Polar {
            (0, TWO_PI)
        } else {
            (doc.x_min, doc.x_max)
        };
        let step = if doc.mode == CoordMode::Polar {
            PI / 12
        } else {
            ((doc.x_max - doc.x_min) / 24).max(ONE / 16)
        };
        let Some(val) = adjust_q16(args, doc.trace_x, step, lo, hi) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_trace_x(val, true);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "trace", doc.mode.var_name(), &fmt_q16(val, 2));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "integral") {
        if let (Some(sa), Some(sb)) = (parse_kv_arg(args, "a"), parse_kv_arg(args, "b")) {
            if let (Some(a), Some(b)) = (parse_q16(sa), parse_q16(sb)) {
                doc.set_integral_bounds(a, b);
                doc.sem_log.log_cmd(
                    ts,
                    LogActor::Agent,
                    0,
                    "integral",
                    "bounds",
                    &format!("[{},{}]", fmt_q16(a, 2), fmt_q16(b, 2)),
                );
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        if doc.parse_and_set_integral_bounds(args) {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "integral", "bounds", args);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "mode") {
        let target = match args.to_ascii_lowercase().as_str() {
            "cartesian" | "cart" | "xy" => Some(CoordMode::Cartesian),
            "polar" | "rt" => Some(CoordMode::Polar),
            "" | "toggle" => Some(match doc.mode {
                CoordMode::Cartesian => CoordMode::Polar,
                CoordMode::Polar => CoordMode::Cartesian,
            }),
            _ => None,
        };
        let Some(m) = target else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_mode(m);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "mode", "coords", m.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preset") {
        let idx = if args.is_empty() || args.eq_ignore_ascii_case("next") {
            Some((doc.preset_idx.unwrap_or(PRESET_COUNT - 1) + 1) % PRESET_COUNT)
        } else if let Ok(n) = args.parse::<usize>() {
            if n < PRESET_COUNT { Some(n) } else { None }
        } else {
            None
        };
        let Some(i) = idx else {
            return SemanticOutcome::Unsupported;
        };
        doc.load_preset(i);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "preset", PRESET_NAMES[i], "loaded");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pan") {
        let out = apply_canvas_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "pan", "viewport", args);
        }
        return out;
    }

    if verb_eq(verb, "zoom") {
        let out = match args.to_ascii_lowercase().as_str() {
            "in" | "+" | "inc" => {
                doc.zoom(true);
                SemanticOutcome::Ok
            }
            "out" | "-" | "dec" => {
                doc.zoom(false);
                SemanticOutcome::Ok
            }
            "reset" | "home" | "1:1" => {
                doc.reset_view();
                SemanticOutcome::Ok
            }
            "fit" => {
                doc.fit_view_y();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
        if out == SemanticOutcome::Ok {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "zoom", "viewport", args);
        }
        return out;
    }

    if verb_eq(verb, "view") {
        let (Some(s_xmin), Some(s_xmax), Some(s_ymin), Some(s_ymax)) = (
            parse_kv_arg(args, "xmin"),
            parse_kv_arg(args, "xmax"),
            parse_kv_arg(args, "ymin"),
            parse_kv_arg(args, "ymax"),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        let (Some(xmin), Some(xmax), Some(ymin), Some(ymax)) = (
            parse_q16(s_xmin),
            parse_q16(s_xmax),
            parse_q16(s_ymin),
            parse_q16(s_ymax),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.set_viewport(xmin, xmax, ymin, ymax) {
            doc.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "view", "viewport", args);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "grid") {
        let Some(next) = apply_bool_toggle(doc.show_grid, args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.show_grid != next {
            doc.toggle_grid();
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "grid", "overlay", if next { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "axes") {
        let Some(next) = apply_bool_toggle(doc.show_axes, args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.show_axes != next {
            doc.toggle_axes();
        }
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "axes", "overlay", if next { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tangent") {
        let Some(next) = apply_bool_toggle(doc.show_tangent, args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.show_tangent != next {
            doc.toggle_tangent();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "tangent",
            "overlay",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shade") {
        let Some(next) = apply_bool_toggle(doc.show_integral, args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.show_integral != next {
            doc.toggle_integral();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "shade",
            "overlay",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "points") {
        let Some(next) = apply_bool_toggle(doc.show_points, args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.show_points != next {
            doc.toggle_points();
        }
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "points",
            "overlay",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "undo", "history", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "redo", "history", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = args.trim().trim_matches('"').trim_matches('\'');
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path: {}", doc.file_path);
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "path", "workspace", p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        if let Some(p) = parse_kv_arg(args, "path") {
            if !p.is_empty() {
                doc.file_path = String::from(p);
            }
        }
        if let Err(e) = doc.save_project_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        if let Some(p) = parse_kv_arg(args, "path") {
            if !p.is_empty() {
                doc.file_path = String::from(p);
            }
        }
        if let Err(e) = doc.load_project_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        match args.to_ascii_lowercase().as_str() {
            "svg" => {
                if let Err(e) = doc.export_svg_to_fs(fs) {
                    doc.status = format!("SVG failed: {e}");
                }
                return SemanticOutcome::Ok;
            }
            "png" => {
                if let Err(e) = doc.export_png_to_fs(fs) {
                    doc.status = format!("PNG failed: {e}");
                }
                return SemanticOutcome::Ok;
            }
            "pdf" => {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF failed: {e}");
                }
                return SemanticOutcome::Ok;
            }
            _ => return SemanticOutcome::Unsupported,
        }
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
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "help",
            "commands",
            &format!("{} verbs", COMMANDS.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(doc);
        doc.status = format!(
            "Schema v3: graphlab v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            s.len()
        );
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "v3",
            &format!("{} bytes", s.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let vname = doc.mode.var_name();
        let int_s = doc
            .analysis
            .integral
            .map(|v| fmt_q16(v, 3))
            .unwrap_or_else(|| String::from("undef"));
        doc.status = format!(
            "{} | f{}={} | {}0={} | Int={}",
            doc.mode.short_label(),
            doc.active_fn + 1,
            doc.slots[doc.active_fn].text,
            vname,
            fmt_q16(doc.trace_x, 2),
            int_s,
        );
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "graphlab", "ok");
        return SemanticOutcome::Ok;
    }

    doc.sem_log
        .log_error(ts, NID_APP_CTL, "cmd.unknown", verb, "unknown verb");
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` command, mutating visible document state immediately.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut GraphDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                apply_canvas_scroll(doc, arg)
            }
            SemanticAction::Toggle | SemanticAction::Select => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_project_to_fs(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_project_from_fs(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("Path: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_SVG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_svg_to_fs(fs) {
                    doc.status = format!("SVG failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PNG => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_png_to_fs(fs) {
                    doc.status = format!("PNG failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_EXPORT_PDF => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.export_pdf_to_fs(fs) {
                    doc.status = format!("PDF failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REDO => match action {
            SemanticAction::Invoke => {
                doc.redo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_MODE_CART => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_mode(CoordMode::Cartesian);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_MODE_POLAR => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.set_mode(CoordMode::Polar);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRID => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_grid();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_AXES => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_axes();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TANGENT => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_tangent();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_INTEGRAL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_integral();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_POINTS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_points();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_VIEW | NID_VIEW_HOME => match action {
            SemanticAction::Invoke => {
                doc.reset_view();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_VIEW_FIT => match action {
            SemanticAction::Invoke => {
                doc.fit_view_y();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAN_LEFT => match action {
            SemanticAction::Invoke => {
                doc.pan(-1, 0, 5);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAN_RIGHT => match action {
            SemanticAction::Invoke => {
                doc.pan(1, 0, 5);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAN_UP => match action {
            SemanticAction::Invoke => {
                doc.pan(0, 1, 5);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_PAN_DOWN => match action {
            SemanticAction::Invoke => {
                doc.pan(0, -1, 5);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                doc.zoom(false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                doc.zoom(true);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACE_DEC => match action {
            SemanticAction::Invoke => {
                doc.nudge_trace(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACE_INC => match action {
            SemanticAction::Invoke => {
                doc.nudge_trace(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACE_VAL => match action {
            SemanticAction::SetValue(v) | SemanticAction::Adjust(v) => {
                let (lo, hi) = if doc.mode == CoordMode::Polar {
                    (0, TWO_PI)
                } else {
                    (doc.x_min, doc.x_max)
                };
                let step = if doc.mode == CoordMode::Polar {
                    PI / 12
                } else {
                    ((doc.x_max - doc.x_min) / 24).max(ONE / 16)
                };
                if let Some(q) = adjust_q16(v, doc.trace_x, step, lo, hi) {
                    doc.set_trace_x(q, true);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.nudge_trace(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_INT_A_DEC => match action {
            SemanticAction::Invoke => {
                doc.nudge_int_a(-HALF);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_INT_A_INC => match action {
            SemanticAction::Invoke => {
                doc.nudge_int_a(HALF);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_INT_B_DEC => match action {
            SemanticAction::Invoke => {
                doc.nudge_int_b(-HALF);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_INT_B_INC => match action {
            SemanticAction::Invoke => {
                doc.nudge_int_b(HALF);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_INT_BOUNDS => match action {
            SemanticAction::SetValue(v) | SemanticAction::Adjust(v) => {
                if doc.parse_and_set_integral_bounds(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                doc.set_integral_bounds(0, PI);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                apply_canvas_scroll(doc, arg)
            }
            SemanticAction::SetValue(cmd) => {
                if let Some(rest) = cmd.strip_prefix("trace:") {
                    if let Some(q) = parse_q16(rest) {
                        doc.set_trace_x(q, true);
                        return SemanticOutcome::Ok;
                    }
                } else if cmd == "zoom:in" {
                    doc.zoom(true);
                    return SemanticOutcome::Ok;
                } else if cmd == "zoom:out" {
                    doc.zoom(false);
                    return SemanticOutcome::Ok;
                } else if cmd == "reset" {
                    doc.reset_view();
                    return SemanticOutcome::Ok;
                }
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Toggle => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => match action
        {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.load_preset((id - NID_PRESET_BASE) as usize);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_EXPR_VIS_BASE..NID_EXPR_VIS_BASE + EXPR_SLOTS as u32).contains(&id) => {
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    doc.toggle_expr_visible((id - NID_EXPR_VIS_BASE) as usize);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_EXPR_SEL_BASE..NID_EXPR_SEL_BASE + EXPR_SLOTS as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_active_fn((id - NID_EXPR_SEL_BASE) as usize);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_EXPR_INPUT_BASE..NID_EXPR_INPUT_BASE + EXPR_SLOTS as u32).contains(&id) => {
            let idx = (id - NID_EXPR_INPUT_BASE) as usize;
            match action {
                SemanticAction::SetValue(v) => {
                    doc.set_expr(idx, v);
                    doc.focus = FocusField::Expr(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    doc.focus = FocusField::Expr(idx);
                    doc.set_active_fn(idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_PARAM_DEC_BASE..NID_PARAM_DEC_BASE + PARAM_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke => {
                    doc.nudge_param((id - NID_PARAM_DEC_BASE) as usize, -PARAM_STEP);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + PARAM_COUNT as u32).contains(&id) => {
            match action {
                SemanticAction::Invoke => {
                    doc.nudge_param((id - NID_PARAM_INC_BASE) as usize, PARAM_STEP);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        id if (NID_PARAM_VAL_BASE..NID_PARAM_VAL_BASE + PARAM_COUNT as u32).contains(&id) => {
            let idx = (id - NID_PARAM_VAL_BASE) as usize;
            match action {
                SemanticAction::SetValue(v) | SemanticAction::Adjust(v) => {
                    if let Some(q) = adjust_q16(v, doc.params[idx], PARAM_STEP, PARAM_MIN, PARAM_MAX)
                    {
                        doc.set_param(idx, q, true);
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                SemanticAction::Invoke | SemanticAction::Select => {
                    doc.set_param(idx, ONE, true);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CARD_DERIV | NID_CARD_INTEGRAL | NID_CARD_POINTS | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
