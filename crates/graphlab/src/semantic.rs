//! GraphLab OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//!
//! Exposes 62 bounded semantic nodes (`<= 96` max, 58 labeled interactive controls + 4
//! live calculus/status readouts) with unique non-zero IDs and pairwise non-overlapping
//! in-bounds `Rect`s.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::fixed::{fmt_q16, fmt_q16_compact, parse_q16, HALF, ONE};
use crate::layout::{
    self, CARD_DERIV_RECT, CARD_INTEGRAL_RECT, CARD_POINTS_RECT, EXPR_SLOTS, PARAM_COUNT,
    PLOT_CARD_RECT, PRESET_COUNT, STATUS_RECT,
};
use crate::model::{
    CoordMode, FocusField, GraphDocument, PARAM_NAMES, PARAM_STEP, PRESET_NAMES,
};

// Stable unique non-zero semantic node IDs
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
pub const NID_PARAM_VAL_BASE: u32 = 58; // 58..=60 (a, b, c sliders/setters)
pub const NID_PARAM_INC_BASE: u32 = 62; // 62..=64 (a+, b+, c+)

pub const NID_TRACE_DEC: u32 = 66;
pub const NID_TRACE_VAL: u32 = 67;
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

pub const NID_CANVAS: u32 = 90;
pub const NID_CARD_DERIV: u32 = 91;
pub const NID_CARD_INTEGRAL: u32 = 92;
pub const NID_CARD_POINTS: u32 = 93;
pub const NID_STATUS: u32 = 94;

pub fn build_semantic_tree(doc: &GraphDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
            &format!("Expression f{}({})", i + 1, doc.mode.var_name()),
            &slot.text,
            doc.focus == FocusField::Expr(i),
        );
    }

    // 4. Parameter Sliders a, b, c (3 x 3 = 9 interactive controls)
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
        tree.textbox(
            NID_PARAM_VAL_BASE + i as u32,
            layout::param_slider_rect(i),
            &format!("Parameter {pname}"),
            &val_s,
            false,
        );
        tree.button(
            NID_PARAM_INC_BASE + i as u32,
            layout::param_inc_rect(i),
            &format!("Increase Parameter {pname}"),
            true,
            false,
        );
    }

    // 5. Trace & Integral Controls (8 interactive controls)
    let vname = doc.mode.var_name();
    tree.button(NID_TRACE_DEC, layout::trace_dec_rect(), &format!("Decrease Trace {vname}0"), true, false);
    tree.textbox(
        NID_TRACE_VAL,
        layout::trace_slider_rect(),
        &format!("Trace Cursor {vname}0"),
        &fmt_q16(doc.trace_x, 2),
        false,
    );
    tree.button(NID_TRACE_INC, layout::trace_inc_rect(), &format!("Increase Trace {vname}0"), true, false);

    tree.button(NID_INT_A_DEC, layout::int_a_dec_rect(), "Decrease Integral Lower Bound a", true, false);
    tree.button(NID_INT_A_INC, layout::int_a_inc_rect(), "Increase Integral Lower Bound a", true, false);
    tree.textbox(
        NID_INT_BOUNDS,
        layout::int_bounds_rect(),
        "Integral Bounds [a, b]",
        &format!("{},{}", fmt_q16(doc.int_a, 2), fmt_q16(doc.int_b, 2)),
        false,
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

    // 7. Interactive Plot Canvas (1 interactive control)
    let canvas_val = format!(
        "{} X:[{},{}] Y:[{},{}]",
        doc.mode.short_label(),
        fmt_q16_compact(doc.x_min),
        fmt_q16_compact(doc.x_max),
        fmt_q16_compact(doc.y_min),
        fmt_q16_compact(doc.y_max),
    );
    tree.document(NID_CANVAS, PLOT_CARD_RECT, "GraphLab Plot Canvas", &canvas_val, false);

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

/// Dispatch an incoming `OP_SEMANTIC_ACT` command, mutating visible document state immediately.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut GraphDocument,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        NID_SAVE => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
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
        NID_EXPORT_SVG => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_UNDO => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_MODE_CART => {
            doc.set_mode(CoordMode::Cartesian);
            SemanticOutcome::Ok
        }
        NID_MODE_POLAR => {
            doc.set_mode(CoordMode::Polar);
            SemanticOutcome::Ok
        }
        NID_GRID => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }
        NID_AXES => {
            doc.toggle_axes();
            SemanticOutcome::Ok
        }
        NID_TANGENT => {
            doc.toggle_tangent();
            SemanticOutcome::Ok
        }
        NID_INTEGRAL => {
            doc.toggle_integral();
            SemanticOutcome::Ok
        }
        NID_POINTS => {
            doc.toggle_points();
            SemanticOutcome::Ok
        }
        NID_RESET_VIEW | NID_VIEW_HOME => {
            doc.reset_view();
            SemanticOutcome::Ok
        }
        NID_VIEW_FIT => {
            doc.fit_view_y();
            SemanticOutcome::Ok
        }
        NID_PAN_LEFT => {
            doc.pan(-1, 0, 5);
            SemanticOutcome::Ok
        }
        NID_PAN_RIGHT => {
            doc.pan(1, 0, 5);
            SemanticOutcome::Ok
        }
        NID_PAN_UP => {
            doc.pan(0, 1, 5);
            SemanticOutcome::Ok
        }
        NID_PAN_DOWN => {
            doc.pan(0, -1, 5);
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT => {
            doc.zoom(false);
            SemanticOutcome::Ok
        }
        NID_ZOOM_IN => {
            doc.zoom(true);
            SemanticOutcome::Ok
        }
        NID_TRACE_DEC => {
            doc.nudge_trace(-1);
            SemanticOutcome::Ok
        }
        NID_TRACE_INC => {
            doc.nudge_trace(1);
            SemanticOutcome::Ok
        }
        NID_TRACE_VAL => match action {
            SemanticAction::SetValue(v) => {
                if let Some(q) = parse_q16(v) {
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_INT_A_DEC => {
            doc.nudge_int_a(-HALF);
            SemanticOutcome::Ok
        }
        NID_INT_A_INC => {
            doc.nudge_int_a(HALF);
            SemanticOutcome::Ok
        }
        NID_INT_B_DEC => {
            doc.nudge_int_b(-HALF);
            SemanticOutcome::Ok
        }
        NID_INT_B_INC => {
            doc.nudge_int_b(HALF);
            SemanticOutcome::Ok
        }
        NID_INT_BOUNDS => match action {
            SemanticAction::SetValue(v) => {
                if doc.parse_and_set_integral_bounds(v) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke => {
                doc.set_integral_bounds(0, crate::fixed::PI);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CANVAS => match action {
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
                SemanticOutcome::Unsupported
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&id) => {
            doc.load_preset((id - NID_PRESET_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_EXPR_VIS_BASE..NID_EXPR_VIS_BASE + EXPR_SLOTS as u32).contains(&id) => {
            doc.toggle_expr_visible((id - NID_EXPR_VIS_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_EXPR_SEL_BASE..NID_EXPR_SEL_BASE + EXPR_SLOTS as u32).contains(&id) => {
            doc.set_active_fn((id - NID_EXPR_SEL_BASE) as usize);
            SemanticOutcome::Ok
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
            doc.nudge_param((id - NID_PARAM_DEC_BASE) as usize, -PARAM_STEP);
            SemanticOutcome::Ok
        }
        id if (NID_PARAM_INC_BASE..NID_PARAM_INC_BASE + PARAM_COUNT as u32).contains(&id) => {
            doc.nudge_param((id - NID_PARAM_INC_BASE) as usize, PARAM_STEP);
            SemanticOutcome::Ok
        }
        id if (NID_PARAM_VAL_BASE..NID_PARAM_VAL_BASE + PARAM_COUNT as u32).contains(&id) => {
            let idx = (id - NID_PARAM_VAL_BASE) as usize;
            match action {
                SemanticAction::SetValue(v) => {
                    if let Some(q) = parse_q16(v) {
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
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CARD_DERIV | NID_CARD_INTEGRAL | NID_CARD_POINTS | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
