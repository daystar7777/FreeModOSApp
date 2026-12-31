//! VectorStudio Pro — OS-Native Semantic Control v3 tree builder, command schema,
//! and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    swatch_name, AlignKind, Document, FocusField, InspectorTab, GRID_STEP, PALETTE, SWATCH_COUNT,
    Tool,
};
use crate::geom::{shape_bbox, Pt};
use crate::layout::{
    self, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, MAX_VISIBLE_SHAPES, STATUS_RECT, VIEWPORT_RECT,
};

// Stable unique non-zero semantic node IDs (`NID_APP_CTL = 1` is reserved)
pub const NID_NEW: u32 = 10;
pub const NID_OPEN: u32 = 11;
pub const NID_SAVE_SVG: u32 = 12;
pub const NID_EXPORT_PNG: u32 = 13;
pub const NID_EXPORT_PDF: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_DUP: u32 = 17;
pub const NID_DEL: u32 = 18;
pub const NID_FRONT: u32 = 19;
pub const NID_BACK: u32 = 20;
pub const NID_ALIGN_BASE: u32 = 21; // 21..=26
pub const NID_ROT15: u32 = 27;
pub const NID_SCALE_DOWN: u32 = 28;
pub const NID_SCALE_UP: u32 = 29;
pub const NID_SNAP: u32 = 30;
pub const NID_HANDLES: u32 = 31;

pub const NID_TOOL_BASE: u32 = 40; // 40..=47
pub const NID_GRAD_TOGGLE: u32 = 48;
pub const NID_STROKE_W_DOWN: u32 = 49;
pub const NID_STROKE_W_UP: u32 = 50;
pub const NID_ARTBOARD_THEME: u32 = 51;
pub const NID_STAR_POLY_MODE: u32 = 52;
pub const NID_STROKE_W_SLIDER: u32 = 53;

pub const NID_FILL_SWATCH_BASE: u32 = 60; // 60..=67
pub const NID_STROKE_SWATCH_BASE: u32 = 70; // 70..=77

pub const NID_TAB_LAYERS: u32 = 80;
pub const NID_TAB_FILES: u32 = 81;
pub const NID_ADD_LAYER: u32 = 82;
pub const NID_OPACITY_DOWN: u32 = 83;
pub const NID_OPACITY_UP: u32 = 84;
pub const NID_GRAD_ANGLE: u32 = 85;
pub const NID_TEXT_INPUT: u32 = 86;
pub const NID_FINISH_PEN_OR_ADD: u32 = 87;
pub const NID_FILENAME: u32 = 88;
pub const NID_SELECTED_INFO: u32 = 89;

pub const NID_LAYER_VIS_BASE: u32 = 90; // 90..=93
pub const NID_LAYERS_LIST: u32 = 95;
pub const NID_OPACITY_SLIDER: u32 = 96;
pub const NID_PROP_GRAD_TOGGLE: u32 = 97;
pub const NID_LAYER_ROW_BASE: u32 = 100; // 100..=103
pub const NID_SHAPE_ROW_BASE: u32 = 110; // 110..=113
pub const NID_SHAPES_LIST: u32 = 115;
pub const NID_SHAPE_SCROLL_UP: u32 = 118;
pub const NID_SHAPE_SCROLL_DOWN: u32 = 119;

pub const NID_FILES_SAVE: u32 = 120;
pub const NID_FILES_LOAD: u32 = 121;
pub const NID_FILES_REFRESH: u32 = 122;
pub const NID_FILES_PNG: u32 = 123;
pub const NID_FILES_PDF: u32 = 124;
pub const NID_FILES_LIST: u32 = 125;
pub const NID_FILE_ROW_BASE: u32 = 130; // 130..=137

pub const NID_ARTBOARD: u32 = 140;
pub const NID_STATUS: u32 = 141;

/// Complete declarative Semantic Control v3 command surface for VectorStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "tool", args: "<sel|pen|rect|rnd|ell|star|line|text>", summary: "Select tool" },
    CommandSpec { verb: "draw", args: "<kind> x= y= [w= h= r= rx= x2= y2= text=]", summary: "Create shape" },
    CommandSpec { verb: "pen.add", args: "x= y= [in_dx= in_dy= out_dx= out_dy=]", summary: "Add pen point" },
    CommandSpec { verb: "pen.finish", args: "[closed|open]", summary: "Finish pen" },
    CommandSpec { verb: "move", args: "dx= dy=", summary: "Move object" },
    CommandSpec { verb: "rotate", args: "<+N|-N|=N>", summary: "Rotate deg" },
    CommandSpec { verb: "scale", args: "<25..400>", summary: "Scale %" },
    CommandSpec { verb: "align", args: "<l|ch|r|t|cv|b>", summary: "Align object" },
    CommandSpec { verb: "fill", args: "<0..7|name>", summary: "Fill swatch" },
    CommandSpec { verb: "stroke", args: "<0..7|name>", summary: "Stroke swatch" },
    CommandSpec { verb: "stroke_width", args: "<+N|-N|=N>", summary: "Stroke 0..16" },
    CommandSpec { verb: "opacity", args: "<+N|-N|=N>", summary: "Opacity 10..100" },
    CommandSpec { verb: "gradient", args: "<on|off|angle=N>", summary: "Gradient fill" },
    CommandSpec { verb: "text", args: "<TEXT>", summary: "Set/add text" },
    CommandSpec { verb: "undo", args: "", summary: "Undo" },
    CommandSpec { verb: "redo", args: "", summary: "Redo" },
    CommandSpec { verb: "duplicate", args: "", summary: "Duplicate" },
    CommandSpec { verb: "delete", args: "", summary: "Delete" },
    CommandSpec { verb: "front", args: "", summary: "To front" },
    CommandSpec { verb: "back", args: "", summary: "To back" },
    CommandSpec { verb: "layer.add", args: "[name]", summary: "Add layer" },
    CommandSpec { verb: "layer.select", args: "<idx>", summary: "Select layer" },
    CommandSpec { verb: "layer.visible", args: "<idx> [on|off]", summary: "Layer vis" },
    CommandSpec { verb: "layer.delete", args: "<idx>", summary: "Delete layer" },
    CommandSpec { verb: "shape.select", args: "<idx|id=N>", summary: "Select obj" },
    CommandSpec { verb: "shape.scroll", args: "<up|down|top|bot>", summary: "Scroll objs" },
    CommandSpec { verb: "snap", args: "<on|off>", summary: "Snap grid" },
    CommandSpec { verb: "handles", args: "<on|off>", summary: "Bezier handles" },
    CommandSpec { verb: "theme", args: "<dark|light>", summary: "Artboard theme" },
    CommandSpec { verb: "star_mode", args: "<star|hex>", summary: "Star/hex mode" },
    CommandSpec { verb: "tab", args: "<layers|files>", summary: "Inspector tab" },
    CommandSpec { verb: "new", args: "", summary: "Blank artboard" },
    CommandSpec { verb: "starter", args: "", summary: "Starter art" },
    CommandSpec { verb: "path", args: "<FILE>", summary: "SVG path" },
    CommandSpec { verb: "save_svg", args: "[path]", summary: "Save SVG" },
    CommandSpec { verb: "open_svg", args: "[path]", summary: "Open SVG" },
    CommandSpec { verb: "export_png", args: "", summary: "Export PNG" },
    CommandSpec { verb: "export_pdf", args: "", summary: "Export PDF" },
    CommandSpec { verb: "status", args: "", summary: "Status" },
    CommandSpec { verb: "help", args: "", summary: "Help" },
    CommandSpec { verb: "schema", args: "", summary: "Schema info" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for VectorStudio Pro.
pub fn schema_json(doc: &Document) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("vectorstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Helper to determine which shapes from the active layer are currently shown in the inspector.
pub fn visible_active_shapes(doc: &Document) -> usize {
    let Some(layer) = doc.layers.get(doc.active_layer) else {
        return 0;
    };
    let scroll = doc
        .shape_scroll
        .min(layer.shapes.len().saturating_sub(MAX_VISIBLE_SHAPES));
    layer
        .shapes
        .len()
        .saturating_sub(scroll)
        .min(MAX_VISIBLE_SHAPES)
}

/// Map visual object row `row` (topmost-first, starting at `doc.shape_scroll`) to shape ID in the active layer.
pub fn shape_id_for_row(doc: &Document, row: usize) -> Option<u32> {
    let layer = doc.layers.get(doc.active_layer)?;
    let scroll = doc
        .shape_scroll
        .min(layer.shapes.len().saturating_sub(MAX_VISIBLE_SHAPES));
    let disp_idx = scroll + row;
    let rev_idx = layer.shapes.len().checked_sub(1 + disp_idx)?;
    layer.shapes.get(rev_idx).map(|s| s.id)
}

/// Build the complete bounded (`<= 120` nodes) OS-Native Semantic Control v3 tree for VectorStudio Pro.
pub fn build_semantic_tree(doc: &Document) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`) & Center Vector Artboard (`Role::Canvas`)
    let ctl_summary = format!(
        "{}x{} | {}L {} objs | {} | {}",
        doc.artboard_w,
        doc.artboard_h,
        doc.layers.len(),
        doc.total_shapes(),
        doc.tool.name(),
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "VectorStudio Control", &ctl_summary);

    let sel_name = doc
        .selected_shape()
        .map(|s| s.name.as_str())
        .unwrap_or("none");
    let art_val = format!(
        "{}x{} | {} layers | {} objs | Tool:{} | Sel:{}",
        doc.artboard_w,
        doc.artboard_h,
        doc.layers.len(),
        doc.total_shapes(),
        doc.tool.name(),
        sel_name
    );
    let mut art_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_INVOKE | CAP_SET_VALUE;
    if doc.focus == FocusField::None {
        art_st |= ST_FOCUSED;
    }
    tree.push(
        NID_ARTBOARD,
        Role::Canvas,
        art_st,
        VIEWPORT_RECT,
        "Vector Artboard",
        &art_val,
    );

    // 1. Top Toolbar (22 nodes)
    tree.button(NID_NEW, layout::new_btn_rect(), "New", true, false);
    tree.button(
        NID_OPEN,
        layout::open_btn_rect(),
        "Open",
        true,
        doc.inspector_tab == InspectorTab::Files,
    );
    tree.button(NID_SAVE_SVG, layout::save_svg_rect(), "Save SVG", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "PNG", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "PDF", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DUP, layout::dup_rect(), "Duplicate", has_sel, false);
    tree.button(NID_DEL, layout::del_rect(), "Delete", has_sel, false);
    tree.button(NID_FRONT, layout::front_rect(), "Front", has_sel, false);
    tree.button(NID_BACK, layout::back_rect(), "Back", has_sel, false);

    for (i, align) in AlignKind::ALL.iter().copied().enumerate() {
        tree.button(
            NID_ALIGN_BASE + (i as u32),
            layout::align_rect(i),
            align.name(),
            has_sel,
            false,
        );
    }

    tree.button(NID_ROT15, layout::rot15_rect(), "Rotate +15", has_sel, false);
    tree.button(NID_SCALE_DOWN, layout::scale_down_rect(), "Scale -", has_sel, false);
    tree.button(NID_SCALE_UP, layout::scale_up_rect(), "Scale +", has_sel, false);

    tree.checkbox(NID_SNAP, layout::snap_rect(), "Snap", doc.snap_grid, true);
    tree.checkbox(
        NID_HANDLES,
        layout::handles_rect(),
        "Handles",
        doc.show_handles,
        true,
    );

    // 2. Left Tool Strip (30 nodes)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("{} ({})", tool.name(), tool.shortcut());
        tree.button(
            NID_TOOL_BASE + (i as u32),
            layout::tool_rect(i),
            &lbl,
            true,
            doc.tool == tool,
        );
    }
    tree.checkbox(
        NID_GRAD_TOGGLE,
        layout::grad_toggle_rect(),
        "Gradient",
        doc.use_gradient,
        true,
    );
    let sw_val = format!("{}px", doc.stroke_width as i32);
    tree.slider(
        NID_STROKE_W_SLIDER,
        layout::stroke_w_slider_rect(),
        "Stroke W",
        &sw_val,
        true,
        false,
    );
    tree.button(
        NID_STROKE_W_DOWN,
        layout::stroke_w_down_rect(),
        "Stroke -",
        doc.stroke_width > 0.0,
        false,
    );
    tree.button(
        NID_STROKE_W_UP,
        layout::stroke_w_up_rect(),
        "Stroke +",
        doc.stroke_width < 16.0,
        false,
    );
    tree.button(
        NID_ARTBOARD_THEME,
        layout::artboard_theme_rect(),
        if doc.artboard_dark { "Dark" } else { "Light" },
        true,
        doc.artboard_dark,
    );
    tree.button(
        NID_STAR_POLY_MODE,
        layout::star_poly_mode_rect(),
        if doc.star_mode { "Star" } else { "Hex" },
        true,
        doc.star_mode,
    );

    for i in 0..SWATCH_COUNT {
        let flbl = format!("Fill: {}", swatch_name(i));
        tree.button(
            NID_FILL_SWATCH_BASE + (i as u32),
            layout::fill_swatch_rect(i),
            &flbl,
            true,
            doc.fill_idx == i,
        );
        let slbl = format!("Stroke: {}", swatch_name(i));
        tree.button(
            NID_STROKE_SWATCH_BASE + (i as u32),
            layout::stroke_swatch_rect(i),
            &slbl,
            true,
            doc.stroke_idx == i,
        );
    }

    // 3. Right Inspector Tabs + Active Panel
    tree.tab(
        NID_TAB_LAYERS,
        layout::tab_layers_rect(),
        "Layers & Style",
        doc.inspector_tab == InspectorTab::LayersStyle,
        false,
    );
    tree.tab(
        NID_TAB_FILES,
        layout::tab_files_rect(),
        "Files",
        doc.inspector_tab == InspectorTab::Files,
        false,
    );

    match doc.inspector_tab {
        InspectorTab::LayersStyle => {
            let layers_val = format!("{} layers", doc.layers.len());
            tree.list(
                NID_LAYERS_LIST,
                layout::layers_header_rect(),
                "Layers",
                &layers_val,
            );
            tree.button(NID_ADD_LAYER, layout::add_layer_rect(), "Add Layer", true, false);

            let vis_layers = doc.layers.len().min(MAX_VISIBLE_LAYERS);
            for row in 0..vis_layers {
                let layer = &doc.layers[row];
                let vis_lbl = format!("Vis: {}", layer.name);
                let mut vis_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
                if layer.visible {
                    vis_st |= ST_CHECKED;
                }
                tree.push_child(
                    NID_LAYER_VIS_BASE + (row as u32),
                    NID_LAYERS_LIST,
                    Role::Checkbox,
                    vis_st,
                    layout::layer_vis_rect(row),
                    &vis_lbl,
                    "",
                );
                let val = format!(
                    "{} objs{}",
                    layer.shapes.len(),
                    if layer.visible { "" } else { " (hidden)" }
                );
                tree.list_item_in(
                    NID_LAYER_ROW_BASE + (row as u32),
                    NID_LAYERS_LIST,
                    layout::layer_row_rect(row),
                    &layer.name,
                    &val,
                    doc.active_layer == row,
                );
            }

            let total_shapes = doc.active_layer_shape_count();
            let max_scroll = doc.max_shape_scroll();
            let scroll = doc.shape_scroll.min(max_scroll);
            let vis_shapes = visible_active_shapes(doc);
            let shapes_val = if total_shapes == 0 {
                String::from("0 objs")
            } else {
                format!(
                    "{}-{} of {} objs",
                    scroll + 1,
                    scroll + vis_shapes,
                    total_shapes
                )
            };
            tree.scrollarea(
                NID_SHAPES_LIST,
                layout::shapes_header_rect(),
                "Objects",
                &shapes_val,
            );
            tree.button(
                NID_SHAPE_SCROLL_UP,
                layout::shape_scroll_up_rect(),
                "Objects Up",
                scroll > 0,
                false,
            );
            tree.button(
                NID_SHAPE_SCROLL_DOWN,
                layout::shape_scroll_down_rect(),
                "Objects Down",
                scroll < max_scroll,
                false,
            );

            if let Some(layer) = doc.layers.get(doc.active_layer) {
                for row in 0..vis_shapes {
                    let rev_idx = layer.shapes.len() - 1 - (scroll + row);
                    let sh = &layer.shapes[rev_idx];
                    let val = format!("{} #{}", sh.kind.type_name(), sh.id);
                    tree.list_item_in(
                        NID_SHAPE_ROW_BASE + (row as u32),
                        NID_SHAPES_LIST,
                        layout::shape_row_rect(row),
                        &sh.name,
                        &val,
                        doc.selected == Some(sh.id),
                    );
                }
            }

            let sel_summary = if let Some(sh) = doc.selected_shape() {
                let bb = shape_bbox(sh);
                format!(
                    "{} ({},{}) {}x{} {}deg {}%",
                    sh.kind.type_name(),
                    bb.min_x as i32,
                    bb.min_y as i32,
                    bb.width() as i32,
                    bb.height() as i32,
                    sh.style.rotation_deg as i32,
                    sh.style.opacity
                )
            } else {
                String::from("No object selected")
            };
            tree.label_val(
                NID_SELECTED_INFO,
                layout::selected_info_rect(),
                "Selection",
                &sel_summary,
            );

            tree.button(
                NID_OPACITY_DOWN,
                layout::opacity_down_rect(),
                "Opacity -",
                has_sel,
                false,
            );
            let op_val = format!("{}%", doc.opacity);
            tree.slider(
                NID_OPACITY_SLIDER,
                layout::opacity_slider_rect(),
                "Opacity",
                &op_val,
                true,
                false,
            );
            tree.button(
                NID_OPACITY_UP,
                layout::opacity_up_rect(),
                "Opacity +",
                has_sel,
                false,
            );
            tree.checkbox(
                NID_PROP_GRAD_TOGGLE,
                layout::prop_grad_toggle_rect(),
                "Fill Grad",
                doc.use_gradient,
                true,
            );
            let ang_val = format!("{} deg", doc.gradient_angle as i32);
            tree.push(
                NID_GRAD_ANGLE,
                Role::Slider,
                ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
                layout::prop_grad_angle_rect(),
                "Grad Angle",
                &ang_val,
            );

            tree.textbox(
                NID_TEXT_INPUT,
                layout::text_input_rect(),
                "Text",
                doc.selected_text_content(),
                doc.focus == FocusField::TextContent,
            );

            let pen_btn_lbl = if !doc.pen_draft.is_empty() {
                format!("Finish Pen ({})", doc.pen_draft.len())
            } else {
                format!("Add {}", doc.tool.name())
            };
            tree.button(
                NID_FINISH_PEN_OR_ADD,
                layout::finish_pen_or_add_rect(),
                &pen_btn_lbl,
                true,
                false,
            );

            tree.textbox(
                NID_FILENAME,
                layout::filename_quick_rect(),
                "SVG Path",
                &doc.file_path,
                doc.focus == FocusField::Filename,
            );
        }
        InspectorTab::Files => {
            tree.textbox(
                NID_FILENAME,
                layout::files_path_input_rect(),
                "SVG File Path",
                &doc.file_path,
                doc.focus == FocusField::Filename,
            );
            tree.button(NID_FILES_SAVE, layout::files_save_rect(), "Save SVG File", true, false);
            tree.button(NID_FILES_LOAD, layout::files_load_rect(), "Load SVG File", true, false);
            tree.button(
                NID_FILES_REFRESH,
                layout::files_refresh_rect(),
                "Refresh /home",
                true,
                false,
            );
            tree.button(
                NID_FILES_PNG,
                layout::files_export_png_rect(),
                "Export PNG File",
                true,
                false,
            );
            tree.button(
                NID_FILES_PDF,
                layout::files_export_pdf_rect(),
                "Export PDF File",
                true,
                false,
            );

            let files_val = format!("{} SVG files", doc.home_files.len());
            tree.list(
                NID_FILES_LIST,
                layout::files_header_rect(),
                "Home SVG Files",
                &files_val,
            );
            let vis_files = doc.home_files.len().min(MAX_VISIBLE_FILES);
            for row in 0..vis_files {
                let path = &doc.home_files[row];
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item_in(
                    NID_FILE_ROW_BASE + (row as u32),
                    NID_FILES_LIST,
                    layout::file_row_rect(row),
                    fname,
                    path,
                    doc.file_path == *path,
                );
            }
        }
    }

    // 4. Status Bar
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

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

fn parse_tool_name(s: &str) -> Option<Tool> {
    let t = s.trim();
    if verb_eq(t, "select") || verb_eq(t, "sel") || verb_eq(t, "v") {
        Some(Tool::Select)
    } else if verb_eq(t, "pen") || verb_eq(t, "bezier") || verb_eq(t, "p") {
        Some(Tool::Pen)
    } else if verb_eq(t, "rect") || verb_eq(t, "rectangle") || verb_eq(t, "r") {
        Some(Tool::Rect)
    } else if verb_eq(t, "roundrect") || verb_eq(t, "rounded") || verb_eq(t, "u") {
        Some(Tool::RoundRect)
    } else if verb_eq(t, "ellipse") || verb_eq(t, "circle") || verb_eq(t, "e") {
        Some(Tool::Ellipse)
    } else if verb_eq(t, "star") || verb_eq(t, "poly") || verb_eq(t, "starpoly") || verb_eq(t, "s") {
        Some(Tool::StarPoly)
    } else if verb_eq(t, "line") || verb_eq(t, "arrow") || verb_eq(t, "l") {
        Some(Tool::Line)
    } else if verb_eq(t, "text") || verb_eq(t, "t") {
        Some(Tool::Text)
    } else {
        None
    }
}

fn parse_swatch(arg: &str) -> Option<usize> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return (idx < SWATCH_COUNT).then_some(idx);
    }
    for (i, &(_, name)) in PALETTE.iter().enumerate() {
        if s.eq_ignore_ascii_case(name) {
            return Some(i);
        }
    }
    if verb_eq(s, "blue") || verb_eq(s, "royal") {
        Some(0)
    } else if verb_eq(s, "cyan") || verb_eq(s, "sky") {
        Some(1)
    } else if verb_eq(s, "green") || verb_eq(s, "emerald") {
        Some(2)
    } else if verb_eq(s, "yellow") || verb_eq(s, "amber") || verb_eq(s, "gold") {
        Some(3)
    } else if verb_eq(s, "red") || verb_eq(s, "rose") {
        Some(4)
    } else if verb_eq(s, "purple") || verb_eq(s, "violet") {
        Some(5)
    } else if verb_eq(s, "white") {
        Some(6)
    } else if verb_eq(s, "black") || verb_eq(s, "ink") {
        Some(7)
    } else {
        None
    }
}

fn parse_align(arg: &str) -> Option<AlignKind> {
    let s = arg.trim();
    if verb_eq(s, "left") || verb_eq(s, "l") {
        Some(AlignKind::Left)
    } else if verb_eq(s, "center_h") || verb_eq(s, "centerh") || verb_eq(s, "ch") || verb_eq(s, "c") {
        Some(AlignKind::CenterH)
    } else if verb_eq(s, "right") || verb_eq(s, "r") {
        Some(AlignKind::Right)
    } else if verb_eq(s, "top") || verb_eq(s, "t") {
        Some(AlignKind::Top)
    } else if verb_eq(s, "center_v") || verb_eq(s, "centerv") || verb_eq(s, "cv") || verb_eq(s, "m") {
        Some(AlignKind::CenterV)
    } else if verb_eq(s, "bottom") || verb_eq(s, "b") {
        Some(AlignKind::Bottom)
    } else {
        None
    }
}

fn parse_i32_kv(args: &str, key: &str) -> Option<i32> {
    parse_kv_arg(args, key)?.parse::<i32>().ok()
}

fn handle_shape_scroll(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_s = doc.max_shape_scroll();
    if verb_eq(s, "up") {
        doc.scroll_shapes(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_shapes(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_shapes(-(MAX_VISIBLE_SHAPES as isize));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_shapes(MAX_VISIBLE_SHAPES as isize);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.shape_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.shape_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, doc.shape_scroll as i32, 1, 0, max_s as i32) {
        doc.shape_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Objects scroll {}/{}", doc.shape_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_artboard_scroll(doc: &mut Document, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let step = if doc.snap_grid { GRID_STEP } else { 8.0 };
    if verb_eq(s, "left") {
        return if doc.nudge_selected(-step, 0.0) {
            SemanticOutcome::Ok
        } else {
            handle_shape_scroll(doc, "up")
        };
    }
    if verb_eq(s, "right") {
        return if doc.nudge_selected(step, 0.0) {
            SemanticOutcome::Ok
        } else {
            handle_shape_scroll(doc, "down")
        };
    }
    if verb_eq(s, "up") {
        return if doc.nudge_selected(0.0, -step) {
            SemanticOutcome::Ok
        } else {
            handle_shape_scroll(doc, "up")
        };
    }
    if verb_eq(s, "down") {
        return if doc.nudge_selected(0.0, step) {
            SemanticOutcome::Ok
        } else {
            handle_shape_scroll(doc, "down")
        };
    }
    if parse_kv_arg(s, "dx").is_some() || parse_kv_arg(s, "dy").is_some() {
        let dx = parse_i32_kv(s, "dx").unwrap_or(0) as f32;
        let dy = parse_i32_kv(s, "dy").unwrap_or(0) as f32;
        return if doc.nudge_selected(dx, dy) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    handle_shape_scroll(doc, s)
}

fn run_save_svg(doc: &mut Document, fs: &mut dyn FsBackend, node_id: u32) {
    match doc.save_svg_to_fs(fs) {
        Ok(bytes) => {
            let path = doc.file_path.clone();
            let objs = doc.total_shapes();
            doc.sem_log
                .log_file(0, LogActor::Agent, "svg.save", &path, &format!("{bytes}B {objs} objs"));
        }
        Err(e) => {
            let path = doc.file_path.clone();
            doc.status = format!("Save SVG failed: {e}");
            doc.sem_log.log_error(0, node_id, "svg.save", &path, &e);
        }
    }
}

fn run_open_svg(doc: &mut Document, fs: &dyn FsBackend, node_id: u32, path: &str) {
    match doc.open_svg_from_fs(fs, path) {
        Ok(count) => {
            doc.sem_log
                .log_file(0, LogActor::Agent, "svg.open", path, &format!("{count} objs"));
        }
        Err(e) => {
            doc.status = format!("Open failed: {e}");
            doc.sem_log.log_error(0, node_id, "svg.open", path, &e);
        }
    }
}

fn run_export_png(doc: &mut Document, fs: &mut dyn FsBackend, node_id: u32) {
    match doc.export_png_to_fs(fs) {
        Ok((path, bytes)) => {
            doc.sem_log
                .log_file(0, LogActor::Agent, "png.export", &path, &format!("{bytes}B"));
        }
        Err(e) => {
            let path = doc.export_path_with_ext("png");
            doc.status = format!("Export PNG failed: {e}");
            doc.sem_log.log_error(0, node_id, "png.export", &path, &e);
        }
    }
}

fn run_export_pdf(doc: &mut Document, fs: &mut dyn FsBackend, node_id: u32) {
    match doc.export_pdf_to_fs(fs) {
        Ok((path, bytes)) => {
            doc.sem_log
                .log_file(0, LogActor::Agent, "pdf.export", &path, &format!("{bytes}B"));
        }
        Err(e) => {
            let path = doc.export_path_with_ext("pdf");
            doc.status = format!("Export PDF failed: {e}");
            doc.sem_log.log_error(0, node_id, "pdf.export", &path, &e);
        }
    }
}

/// Execute a Semantic Control v3 command string against VectorStudio Pro `Document` & `FsBackend`.
pub fn execute_command(
    doc: &mut Document,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "tool") {
        let (tok, _) = parse_command_line(args);
        let Some(tool) = parse_tool_name(tok) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.tool == Tool::Pen && !doc.pen_draft.is_empty() {
            doc.finish_pen_path(false);
        }
        doc.tool = tool;
        doc.focus = FocusField::None;
        doc.status = format!("Tool: {}", tool.name());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draw") {
        let (first, rest) = parse_command_line(args);
        let (kind_str, kv) = if first.contains('=') {
            match parse_kv_arg(args, "kind") {
                Some(k) => (k, args),
                None => return SemanticOutcome::Unsupported,
            }
        } else {
            (first, rest)
        };
        let Some(x) = parse_i32_kv(kv, "x") else {
            return SemanticOutcome::Unsupported;
        };
        let Some(y) = parse_i32_kv(kv, "y") else {
            return SemanticOutcome::Unsupported;
        };
        if verb_eq(kind_str, "rect") || verb_eq(kind_str, "roundrect") {
            let Some(w) = parse_i32_kv(kv, "w") else {
                return SemanticOutcome::Unsupported;
            };
            let Some(h) = parse_i32_kv(kv, "h") else {
                return SemanticOutcome::Unsupported;
            };
            let rx = parse_i32_kv(kv, "rx")
                .unwrap_or(if verb_eq(kind_str, "roundrect") { 14 } else { 0 }) as f32;
            doc.draw_rect_shape(x as f32, y as f32, w as f32, h as f32, rx);
            return SemanticOutcome::Ok;
        }
        if verb_eq(kind_str, "ellipse") || verb_eq(kind_str, "circle") {
            let r = parse_i32_kv(kv, "r");
            let rx = parse_i32_kv(kv, "rx").or(r).or_else(|| parse_i32_kv(kv, "w").map(|v| v / 2));
            let ry = parse_i32_kv(kv, "ry").or(r).or_else(|| parse_i32_kv(kv, "h").map(|v| v / 2));
            let (Some(rx), Some(ry)) = (rx, ry) else {
                return SemanticOutcome::Unsupported;
            };
            doc.draw_ellipse_shape(x as f32, y as f32, rx as f32, ry as f32);
            return SemanticOutcome::Ok;
        }
        if verb_eq(kind_str, "star") || verb_eq(kind_str, "hex") || verb_eq(kind_str, "polygon") {
            let r = parse_i32_kv(kv, "r").unwrap_or(44) as f32;
            let is_star = verb_eq(kind_str, "star");
            let sides = parse_i32_kv(kv, "sides")
                .unwrap_or(if is_star { 5 } else { 6 })
                .clamp(3, 12) as u8;
            let inner = if is_star { 0.45 } else { 1.0 };
            doc.draw_polygon_shape(x as f32, y as f32, r, sides, inner);
            return SemanticOutcome::Ok;
        }
        if verb_eq(kind_str, "line") || verb_eq(kind_str, "arrow") {
            let Some(x2) = parse_i32_kv(kv, "x2").or_else(|| parse_i32_kv(kv, "w").map(|w| x + w)) else {
                return SemanticOutcome::Unsupported;
            };
            let Some(y2) = parse_i32_kv(kv, "y2").or_else(|| parse_i32_kv(kv, "h").map(|h| y + h)) else {
                return SemanticOutcome::Unsupported;
            };
            let arrow = verb_eq(kind_str, "arrow")
                || parse_kv_arg(kv, "arrow").is_some_and(|v| verb_eq(v, "on") || v == "1" || verb_eq(v, "true"));
            doc.draw_line_shape(x as f32, y as f32, x2 as f32, y2 as f32, arrow);
            return SemanticOutcome::Ok;
        }
        if verb_eq(kind_str, "text") {
            let txt = parse_kv_arg(kv, "text")
                .or_else(|| parse_kv_arg(kv, "label"))
                .unwrap_or("Vector Label");
            doc.add_text_shape(Pt::new(x as f32, y as f32), txt);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "pen.add") {
        let Some(x) = parse_i32_kv(args, "x") else {
            return SemanticOutcome::Unsupported;
        };
        let Some(y) = parse_i32_kv(args, "y") else {
            return SemanticOutcome::Unsupported;
        };
        let in_dx = parse_i32_kv(args, "in_dx").unwrap_or(0) as f32;
        let in_dy = parse_i32_kv(args, "in_dy").unwrap_or(0) as f32;
        let out_dx = parse_i32_kv(args, "out_dx").unwrap_or(0) as f32;
        let out_dy = parse_i32_kv(args, "out_dy").unwrap_or(0) as f32;
        doc.add_pen_anchor(x as f32, y as f32, in_dx, in_dy, out_dx, out_dy);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "pen.finish") {
        let a = args.trim();
        let closed = if a.is_empty() || verb_eq(a, "open") {
            false
        } else if verb_eq(a, "closed") || verb_eq(a, "close") {
            true
        } else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.finish_pen_path(closed) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "move") {
        if parse_kv_arg(args, "dx").is_none() && parse_kv_arg(args, "dy").is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = parse_i32_kv(args, "dx").unwrap_or(0) as f32;
        let dy = parse_i32_kv(args, "dy").unwrap_or(0) as f32;
        return if doc.nudge_selected(dx, dy) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "rotate") {
        let a = args.trim();
        if a.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let cur = doc
            .selected_shape()
            .map(|s| s.style.rotation_deg as i32)
            .unwrap_or(0);
        if let Some(rest) = a.strip_prefix('=') {
            let Ok(v) = rest.trim().parse::<i32>() else {
                return SemanticOutcome::Unsupported;
            };
            return if doc.set_selected_rotation(v as f32) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        let Some(next) = parse_adjust_delta(a, cur, 15, -3600, 3600) else {
            return SemanticOutcome::Unsupported;
        };
        let ok = if a.starts_with('+') || a.starts_with('-') || verb_eq(a, "inc") || verb_eq(a, "dec") {
            doc.rotate_selected((next - cur) as f32)
        } else {
            doc.set_selected_rotation(next as f32)
        };
        return if ok {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "scale") {
        let a = args.trim().strip_suffix('%').unwrap_or(args.trim()).trim();
        let Ok(pct) = a.parse::<i32>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(25..=400).contains(&pct) {
            return SemanticOutcome::Unsupported;
        }
        let factor = (pct as f32) / 100.0;
        return if doc.scale_selected(factor) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "align") {
        let Some(kind) = parse_align(args) else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.align_selected(kind) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "fill") {
        let Some(idx) = parse_swatch(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_fill_swatch(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stroke") {
        let Some(idx) = parse_swatch(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_stroke_swatch(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "stroke_width") {
        let a = args.trim().strip_suffix("px").unwrap_or(args.trim()).trim();
        let Some(next) = parse_adjust_delta(a, doc.stroke_width as i32, 1, 0, 16) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_stroke_width(next as f32);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "opacity") {
        let a = args.trim().strip_suffix('%').unwrap_or(args.trim()).trim();
        let Some(next) = parse_adjust_delta(a, doc.opacity as i32, 10, 10, 100) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_opacity(next as u8);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "gradient") {
        let a = args.trim();
        if let Some(ang_s) = parse_kv_arg(a, "angle") {
            let Some(next) = parse_adjust_delta(ang_s, doc.gradient_angle as i32, 45, -3600, 3600) else {
                return SemanticOutcome::Unsupported;
            };
            doc.set_gradient_angle(next as f32);
            return SemanticOutcome::Ok;
        }
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_gradient();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.set_gradient_enabled(true);
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.set_gradient_enabled(false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "text") {
        let txt = unquote_if_wrapped(args);
        if txt.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_selected_text_content(txt);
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
    if verb_eq(verb, "duplicate") || verb_eq(verb, "dup") {
        doc.duplicate_selected();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        doc.delete_selected();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "front") {
        doc.bring_to_front();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "back") {
        doc.send_to_back();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.add") {
        let name = unquote_if_wrapped(args);
        doc.add_layer_named(if name.is_empty() { None } else { Some(name) });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= doc.layers.len() {
            return SemanticOutcome::Unsupported;
        }
        doc.select_layer(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.visible") {
        let (idx_tok, mode_tok) = parse_command_line(args);
        let Ok(idx) = idx_tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= doc.layers.len() {
            return SemanticOutcome::Unsupported;
        }
        if mode_tok.is_empty() || verb_eq(mode_tok, "toggle") {
            doc.toggle_layer_visible(idx);
        } else if verb_eq(mode_tok, "on") || mode_tok == "1" || verb_eq(mode_tok, "true") {
            doc.set_layer_visible(idx, true);
        } else if verb_eq(mode_tok, "off") || mode_tok == "0" || verb_eq(mode_tok, "false") {
            doc.set_layer_visible(idx, false);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.delete") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.delete_layer(idx) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "shape.select") {
        let a = args.trim();
        if let Some(id_s) = parse_kv_arg(a, "id") {
            let Ok(sid) = id_s.parse::<u32>() else {
                return SemanticOutcome::Unsupported;
            };
            if doc.find_shape_pos(sid).is_none() {
                return SemanticOutcome::Unsupported;
            }
            doc.select_shape(Some(sid));
            doc.status = format!("Selected shape #{sid}");
            return SemanticOutcome::Ok;
        }
        let Ok(idx) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let Some(layer) = doc.layers.get(doc.active_layer) else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= layer.shapes.len() {
            return SemanticOutcome::Unsupported;
        }
        let rev_idx = layer.shapes.len() - 1 - idx;
        let sid = layer.shapes[rev_idx].id;
        doc.select_shape(Some(sid));
        doc.status = format!("Selected shape #{sid}");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shape.scroll") {
        return handle_shape_scroll(doc, args);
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
            return SemanticOutcome::Unsupported;
        }
        doc.status = String::from(if doc.snap_grid { "Snap Grid ON" } else { "Snap Grid OFF" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "handles") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.show_handles = !doc.show_handles;
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            doc.show_handles = true;
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            doc.show_handles = false;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = String::from(if doc.show_handles {
            "Bezier Handles ON"
        } else {
            "Bezier Handles OFF"
        });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "theme") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.artboard_dark = !doc.artboard_dark;
        } else if verb_eq(a, "dark") {
            doc.artboard_dark = true;
        } else if verb_eq(a, "light") || verb_eq(a, "paper") {
            doc.artboard_dark = false;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = String::from(if doc.artboard_dark {
            "Artboard: Dark Mode"
        } else {
            "Artboard: Light Paper"
        });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "star_mode") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.star_mode = !doc.star_mode;
        } else if verb_eq(a, "star") {
            doc.star_mode = true;
        } else if verb_eq(a, "hex") || verb_eq(a, "hexagon") {
            doc.star_mode = false;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = String::from(if doc.star_mode {
            "Polygon tool: 5-Point Star"
        } else {
            "Polygon tool: Regular Hexagon"
        });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "layers") || a == "0" {
            doc.inspector_tab = InspectorTab::LayersStyle;
        } else if verb_eq(a, "files") || a == "1" {
            doc.inspector_tab = InspectorTab::Files;
            doc.refresh_home_files(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") {
        doc.new_blank_document();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "starter") {
        doc.load_starter_illustration();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = unquote_if_wrapped(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set: {}", doc.file_path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save_svg") {
        let p = unquote_if_wrapped(args);
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        run_save_svg(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "open_svg") {
        let p = unquote_if_wrapped(args);
        let path = if p.is_empty() {
            doc.normalized_svg_path()
        } else {
            String::from(p)
        };
        run_open_svg(doc, fs, NID_APP_CTL, &path);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export_png") {
        run_export_png(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export_pdf") {
        run_export_pdf(doc, fs, NID_APP_CTL);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: tool draw pen.* move rotate scale align fill stroke opacity gradient text layer.* shape.* save_svg export_png export_pdf",
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let sel = doc
            .selected_shape()
            .map(|s| s.name.as_str())
            .unwrap_or("none");
        doc.status = format!(
            "{}x{} | {}L {} objs | tool:{} | sel:{} | op:{}% | sw:{}px",
            doc.artboard_w,
            doc.artboard_h,
            doc.layers.len(),
            doc.total_shapes(),
            doc.tool.name(),
            sel,
            doc.opacity,
            doc.stroke_width as i32
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `Document` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut Document,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root App Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_NEW if is_click => {
            doc.new_blank_document();
            SemanticOutcome::Ok
        }
        NID_OPEN if is_click => {
            doc.inspector_tab = InspectorTab::Files;
            doc.refresh_home_files(fs);
            doc.status = format!("Found {} SVG file(s) in /home", doc.home_files.len());
            SemanticOutcome::Ok
        }
        NID_SAVE_SVG | NID_FILES_SAVE if is_click => {
            run_save_svg(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG | NID_FILES_PNG if is_click => {
            run_export_png(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF | NID_FILES_PDF if is_click => {
            run_export_pdf(doc, fs, node_id);
            SemanticOutcome::Ok
        }
        NID_FILES_LOAD if is_click => {
            let path = doc.normalized_svg_path();
            run_open_svg(doc, fs, node_id, &path);
            SemanticOutcome::Ok
        }
        NID_FILES_REFRESH if is_click => {
            doc.refresh_home_files(fs);
            doc.status = format!("Refreshed /home ({} SVG files)", doc.home_files.len());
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
        NID_DUP if is_click => {
            doc.duplicate_selected();
            SemanticOutcome::Ok
        }
        NID_DEL if is_click => {
            doc.delete_selected();
            SemanticOutcome::Ok
        }
        NID_FRONT if is_click => {
            doc.bring_to_front();
            SemanticOutcome::Ok
        }
        NID_BACK if is_click => {
            doc.send_to_back();
            SemanticOutcome::Ok
        }
        id if (NID_ALIGN_BASE..NID_ALIGN_BASE + AlignKind::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_ALIGN_BASE) as usize;
            doc.align_selected(AlignKind::ALL[idx]);
            SemanticOutcome::Ok
        }
        NID_ROT15 if is_click => {
            doc.rotate_selected(15.0);
            SemanticOutcome::Ok
        }
        NID_SCALE_DOWN if is_click => {
            doc.scale_selected(0.85);
            SemanticOutcome::Ok
        }
        NID_SCALE_UP if is_click => {
            doc.scale_selected(1.15);
            SemanticOutcome::Ok
        }
        NID_SNAP if is_toggle => {
            doc.snap_grid = !doc.snap_grid;
            doc.status = String::from(if doc.snap_grid {
                "Snap Grid ON"
            } else {
                "Snap Grid OFF"
            });
            SemanticOutcome::Ok
        }
        NID_HANDLES if is_toggle => {
            doc.show_handles = !doc.show_handles;
            doc.status = String::from(if doc.show_handles {
                "Bezier Handles ON"
            } else {
                "Bezier Handles OFF"
            });
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            let idx = (id - NID_TOOL_BASE) as usize;
            if doc.tool == Tool::Pen && !doc.pen_draft.is_empty() {
                doc.finish_pen_path(false);
            }
            doc.tool = Tool::from_index(idx);
            doc.status = format!("Tool: {}", doc.tool.name());
            SemanticOutcome::Ok
        }
        NID_GRAD_TOGGLE | NID_PROP_GRAD_TOGGLE if is_toggle => {
            doc.toggle_gradient();
            SemanticOutcome::Ok
        }
        NID_STROKE_W_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix("px").unwrap_or(arg.trim()).trim();
                let Some(next) = parse_adjust_delta(clean, doc.stroke_width as i32, 1, 0, 16) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_stroke_width(next as f32);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_W_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_stroke_width(-1.0);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let Some(next) = parse_adjust_delta(arg, doc.stroke_width as i32, 1, 0, 16) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_stroke_width(next as f32);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STROKE_W_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_stroke_width(1.0);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let Some(next) = parse_adjust_delta(arg, doc.stroke_width as i32, 1, 0, 16) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_stroke_width(next as f32);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ARTBOARD_THEME if is_click => {
            doc.artboard_dark = !doc.artboard_dark;
            doc.status = String::from(if doc.artboard_dark {
                "Artboard: Dark Mode"
            } else {
                "Artboard: Light Paper"
            });
            SemanticOutcome::Ok
        }
        NID_STAR_POLY_MODE if is_click => {
            doc.star_mode = !doc.star_mode;
            doc.status = String::from(if doc.star_mode {
                "Polygon tool: 5-Point Star"
            } else {
                "Polygon tool: Regular Hexagon"
            });
            SemanticOutcome::Ok
        }
        id if (NID_FILL_SWATCH_BASE..NID_FILL_SWATCH_BASE + SWATCH_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.set_fill_swatch((id - NID_FILL_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_STROKE_SWATCH_BASE..NID_STROKE_SWATCH_BASE + SWATCH_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.set_stroke_swatch((id - NID_STROKE_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_TAB_LAYERS if is_click => {
            doc.inspector_tab = InspectorTab::LayersStyle;
            SemanticOutcome::Ok
        }
        NID_TAB_FILES if is_click => {
            doc.inspector_tab = InspectorTab::Files;
            doc.refresh_home_files(fs);
            SemanticOutcome::Ok
        }
        NID_ADD_LAYER if is_click => {
            doc.add_layer();
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_toggle =>
        {
            let idx = (id - NID_LAYER_VIS_BASE) as usize;
            if idx < doc.layers.len() {
                doc.toggle_layer_visible(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_LAYER_ROW_BASE) as usize;
            if idx < doc.layers.len() {
                doc.select_layer(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_SHAPES_LIST => match action {
            SemanticAction::Scroll(arg) => handle_shape_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHAPE_SCROLL_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_shapes(-1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_shape_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SHAPE_SCROLL_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.scroll_shapes(1);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_shape_scroll(doc, arg),
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SHAPE_ROW_BASE..NID_SHAPE_ROW_BASE + MAX_VISIBLE_SHAPES as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_shape_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
            let row = (id - NID_SHAPE_ROW_BASE) as usize;
            if let Some(sid) = shape_id_for_row(doc, row) {
                doc.select_shape(Some(sid));
                doc.status = format!("Selected shape #{sid}");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_OPACITY_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix('%').unwrap_or(arg.trim()).trim();
                let Some(next) = parse_adjust_delta(clean, doc.opacity as i32, 10, 10, 100) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_opacity(next as u8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_DOWN => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_opacity(-10);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let Some(next) = parse_adjust_delta(arg, doc.opacity as i32, 10, 10, 100) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_opacity(next as u8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OPACITY_UP => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_opacity(10);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let Some(next) = parse_adjust_delta(arg, doc.opacity as i32, 10, 10, 100) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_opacity(next as u8);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRAD_ANGLE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.step_gradient_angle();
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let clean = arg.trim().strip_suffix("deg").unwrap_or(arg.trim()).trim();
                let Some(next) = parse_adjust_delta(clean, doc.gradient_angle as i32, 45, -3600, 3600) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_gradient_angle(next as f32);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TEXT_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_selected_text_content(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TextContent;
                doc.inspector_tab = InspectorTab::LayersStyle;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Filename;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FINISH_PEN_OR_ADD if is_click => {
            if !doc.pen_draft.is_empty() {
                doc.finish_pen_path(false);
            } else {
                let t = doc.tool;
                doc.add_quick_shape(t);
            }
            SemanticOutcome::Ok
        }
        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_FILE_ROW_BASE) as usize;
            if let Some(path) = doc.home_files.get(row).cloned() {
                run_open_svg(doc, fs, id, &path);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_ARTBOARD => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_artboard_scroll(doc, arg),
            SemanticAction::Invoke => {
                if !doc.pen_draft.is_empty() {
                    doc.finish_pen_path(false);
                } else {
                    let t = doc.tool;
                    doc.add_quick_shape(t);
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LAYERS_LIST | NID_FILES_LIST | NID_SELECTED_INFO | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        SCHEMA_JSON_MAX,
    };
    use crate::geom::ShapeKind;
    use crate::layout::{WIN_H, WIN_W};
    use studio_io::MemoryFs;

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

    fn assert_non_overlapping_interactive(tree: &SemanticTree) {
        let interactive: Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();
        for i in 0..interactive.len() {
            for j in (i + 1)..interactive.len() {
                assert!(
                    interactive[i].rect.intersect(interactive[j].rect).is_empty(),
                    "overlapping interactive rects: {} ('{}') {:?} vs {} ('{}') {:?}",
                    interactive[i].id,
                    interactive[i].label,
                    interactive[i].rect,
                    interactive[j].id,
                    interactive[j].label,
                    interactive[j].rect
                );
            }
        }
    }

    #[test]
    fn v3_tree_valid_non_overlapping_and_hierarchical_both_tabs() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();
        doc.save_svg_to_fs(&mut fs).expect("save sample svg");

        let t0 = build_semantic_tree(&doc);
        t0.assert_valid_v3(WIN_W, WIN_H);
        assert_non_overlapping_interactive(&t0);
        assert_eq!(t0.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(t0.find(NID_ARTBOARD).unwrap().role, Role::Canvas);
        assert_eq!(t0.find(NID_STROKE_W_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(t0.find(NID_OPACITY_SLIDER).unwrap().role, Role::Slider);
        assert_eq!(t0.find(NID_GRAD_ANGLE).unwrap().role, Role::Slider);
        assert_eq!(t0.find(NID_SHAPES_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(t0.find(NID_LAYER_ROW_BASE).unwrap().parent_id, NID_LAYERS_LIST);
        assert_eq!(t0.find(NID_SHAPE_ROW_BASE).unwrap().parent_id, NID_SHAPES_LIST);

        doc.inspector_tab = InspectorTab::Files;
        doc.refresh_home_files(&fs);
        let t1 = build_semantic_tree(&doc);
        t1.assert_valid_v3(WIN_W, WIN_H);
        assert_non_overlapping_interactive(&t1);
        assert_eq!(t1.find(NID_FILE_ROW_BASE).unwrap().parent_id, NID_FILES_LIST);
    }

    #[test]
    fn v3_all_eight_actions_and_complete_command_surface() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();

        // Adjust sliders (opacity, stroke width, gradient angle)
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_OPACITY_SLIDER, SemanticAction::Adjust("-20")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.opacity, 80);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_STROKE_W_SLIDER, SemanticAction::Adjust("=5")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.stroke_width as i32, 5);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_GRAD_ANGLE, SemanticAction::Adjust("=90")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.gradient_angle as i32, 90);

        // Scroll shapes list and artboard
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHAPES_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.shape_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_SHAPES_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.shape_scroll, 0);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_ARTBOARD, SemanticAction::Scroll("right")),
            SemanticOutcome::Ok
        );

        // Commands via NID_APP_CTL (Command & SetValue fallback) and NID_ARTBOARD
        assert_eq!(
            handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::SetValue("new")),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.total_shapes(), 0);

        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_ARTBOARD,
                SemanticAction::Command("draw rect x=40 y=40 w=140 h=90 rx=10")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("draw ellipse x=240 y=120 rx=45 ry=30")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("draw star x=360 y=120 r=40")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("draw line x=80 y=200 x2=240 y2=240 arrow=on")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("draw text x=60 y=300 text=\"Studio v3\"")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.total_shapes(), 5);

        // Pen path authoring via pen.add + pen.finish
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("pen.add x=100 y=260 out_dx=30 out_dy=-20")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("pen.add x=200 y=260 in_dx=-30 in_dy=-20")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut doc,
                &mut fs,
                NID_APP_CTL,
                SemanticAction::Command("pen.finish closed")
            ),
            SemanticOutcome::Ok
        );
        assert!(matches!(
            doc.selected_shape().unwrap().kind,
            ShapeKind::BezierPath { closed: true, .. }
        ));

        // Transform, style, layers, toggles, I/O, status/help/schema
        for cmd in [
            "tool pen",
            "move dx=12 dy=-8",
            "rotate +30",
            "scale 110",
            "align center_h",
            "fill emerald",
            "stroke 4",
            "stroke_width =4",
            "opacity 85",
            "gradient on",
            "gradient angle=120",
            "duplicate",
            "back",
            "front",
            "delete",
            "undo",
            "redo",
            "layer.add \"Highlights\"",
            "layer.visible 1 off",
            "layer.visible 1 on",
            "layer.select 0",
            "layer.delete 1",
            "shape.select 0",
            "shape.scroll bottom",
            "shape.scroll top",
            "snap off",
            "snap on",
            "handles toggle",
            "theme dark",
            "star_mode hex",
            "tab files",
            "tab layers",
            "path /home/v3_test.svg",
            "save_svg",
            "export_png",
            "export_pdf",
            "open_svg /home/v3_test.svg",
            "text \"Hello v3\"",
            "starter",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(cmd)),
                SemanticOutcome::Ok,
                "command failed: {:?}",
                cmd
            );
        }

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_verb",
            "tool chainsaw",
            "draw rect x=10 y=20",
            "pen.finish sideways",
            "scale 9999",
            "align diagonal",
            "fill rainbow",
            "layer.select 99",
            "layer.delete 99",
            "shape.select 999",
            "tab bogus",
        ] {
            assert_eq!(
                handle_semantic_act(&mut doc, &mut fs, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&doc).assert_valid_v3(WIN_W, WIN_H);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut doc = Document::new();
        let mut fs = MemoryFs::new();
        let tree = build_semantic_tree(&doc);

        let mut logger = core::mem::replace(&mut doc.sem_log, SemanticLogger::new("vectorstudio"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            19,
            Some(SemanticAction::SetValue("opacity =70")),
            &mut logger,
            2000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut doc, &mut fs, nid, act),
        );
        doc.sem_log = logger;

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(doc.opacity, 70);
        assert_eq!(doc.sem_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(doc.sem_log.last().unwrap().verb, "command");
        assert_eq!(doc.sem_log.last().unwrap().target, "VectorStudio Control");

        assert_logger_bounded_and_redacted(&mut doc.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let doc = Document::new();
        let json = schema_json(&doc);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"vectorstudio\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }
        let tree = build_semantic_tree(&doc);
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                let needle = format!("\"id\":{},", n.id);
                assert!(
                    json.contains(&needle),
                    "schema_json missing interactive control id {} ('{}')",
                    n.id,
                    n.label
                );
            }
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&Document::new())"
        );
    }
}
