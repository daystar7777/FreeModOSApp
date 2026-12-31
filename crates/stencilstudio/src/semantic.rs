//! StencilStudio Pro — OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{FocusField, InspectorTab, OpLayer, StencilDoc, Tool, UnitMode};
use crate::layout::{self, MAX_VISIBLE_FILES, MAX_VISIBLE_OBJECTS, STATUS_RECT, VIEWPORT_RECT};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_NEW_MAT: u32 = 10;
pub const NID_LOAD_DEMO: u32 = 11;
pub const NID_OPEN_IMAGE: u32 = 12;
pub const NID_EXPORT_SVG: u32 = 13;
pub const NID_EXPORT_DXF: u32 = 14;
pub const NID_EXPORT_GCODE: u32 = 15;
pub const NID_EXPORT_PDF: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_DUP: u32 = 19;
pub const NID_DEL: u32 = 20;
pub const NID_RUN_ISLAND_CHECK: u32 = 21;
pub const NID_AUTO_BRIDGE_ALL: u32 = 22;
pub const NID_MIRROR_VINYL: u32 = 23;
pub const NID_REG_MARKS: u32 = 24;
pub const NID_WEEDING_BOX: u32 = 25;
pub const NID_SNAP_GRID: u32 = 26;
pub const NID_UNITS_TOGGLE: u32 = 27;
pub const NID_ROT15: u32 = 28;

pub const NID_TOOL_BASE: u32 = 30; // 30..=39 (Select, Bridge, Rect, Circle, Star, Hex, Ring, Letter, Line, Text)
pub const NID_QUICK_ADD: u32 = 40;
pub const NID_SCALE_DOWN: u32 = 41;
pub const NID_SCALE_UP: u32 = 42;
pub const NID_OP_LAYER_BASE: u32 = 43; // 43..=46 (Cut, Score, Engrave, Bridge)
pub const NID_BRIDGE_W_DOWN: u32 = 47;
pub const NID_BRIDGE_W_UP: u32 = 48;
pub const NID_MAT_300: u32 = 49;
pub const NID_MAT_200: u32 = 50;
pub const NID_CLEAR_BRIDGES: u32 = 51;
pub const NID_BRIDGE_W_SLIDER: u32 = 52;

pub const NID_TAB_STENCIL: u32 = 60;
pub const NID_TAB_TRACE: u32 = 61;
pub const NID_TAB_EXPORT: u32 = 62;

pub const NID_ISLAND_CARD: u32 = 70;
pub const NID_INSP_CHECK: u32 = 71;
pub const NID_INSP_AUTO_BRIDGE: u32 = 72;
pub const NID_LAYER_VIS_BASE: u32 = 73; // 73..=76
pub const NID_OBJECTS_LIST: u32 = 77;
pub const NID_OBJ_SCROLL_UP: u32 = 78;
pub const NID_OBJ_SCROLL_DOWN: u32 = 79;
pub const NID_OBJECT_ROW_BASE: u32 = 80; // 80..=85 (children of NID_OBJECTS_LIST)
pub const NID_SELECTION_INFO: u32 = 86;
pub const NID_TEXT_INPUT: u32 = 87;
pub const NID_TELEMETRY_CARD: u32 = 88;
pub const NID_OUTPUT_PATH: u32 = 89;

pub const NID_IMAGE_PATH: u32 = 90;
pub const NID_TRACE_LOAD: u32 = 91;
pub const NID_TRACE_DEMO: u32 = 92;
pub const NID_TRACE_THR_DOWN: u32 = 93;
pub const NID_TRACE_THR_UP: u32 = 94;
pub const NID_TRACE_INVERT: u32 = 95;
pub const NID_TRACE_REFRESH: u32 = 96;
pub const NID_TRACE_SUMMARY: u32 = 97;
pub const NID_TRACE_THR_SLIDER: u32 = 98;
pub const NID_IMAGE_FILES_LIST: u32 = 99;
pub const NID_IMAGE_FILE_ROW_BASE: u32 = 100; // 100..=107 (children of NID_IMAGE_FILES_LIST)

pub const NID_EXPORT_TAB_SVG: u32 = 110;
pub const NID_EXPORT_TAB_DXF: u32 = 111;
pub const NID_EXPORT_TAB_GCODE: u32 = 112;
pub const NID_EXPORT_TAB_PDF: u32 = 113;
pub const NID_EXPORT_TAB_ALL: u32 = 114;
pub const NID_EXPORT_TAB_REFRESH: u32 = 115;
pub const NID_EXPORT_SPEC: u32 = 116;
pub const NID_EXPORT_FILES_LIST: u32 = 119;
pub const NID_EXPORT_FILE_ROW_BASE: u32 = 120; // 120..=127 (children of NID_EXPORT_FILES_LIST)

pub const NID_CUTTING_MAT: u32 = 140;
pub const NID_STATUS: u32 = 141;

/// Complete declarative Semantic Control v3 command surface for StencilStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "new", args: "", summary: "Clear cutting mat to blank workspace" },
    CommandSpec { verb: "demo", args: "", summary: "Load Botanical Badge starter stencil" },
    CommandSpec { verb: "tool", args: "<select|bridge|rect|circle|star|hex|ring|letter|line|text>", summary: "Select active stencil tool" },
    CommandSpec { verb: "add", args: "<shape> [x=<N> y=<N> w=<N> h=<N> r=<N> angle=<N> text=<S>]", summary: "Place stencil shape, line, text, or bridge" },
    CommandSpec { verb: "select", args: "<idx|id=<N>|none>", summary: "Select object by list index or ID" },
    CommandSpec { verb: "move", args: "dx=<N> dy=<N>", summary: "Move selected object in mm" },
    CommandSpec { verb: "rotate", args: "<deg|+N|-N>", summary: "Rotate selected object" },
    CommandSpec { verb: "scale", args: "<factor|up|down>", summary: "Scale selected object" },
    CommandSpec { verb: "dup", args: "", summary: "Duplicate selected object" },
    CommandSpec { verb: "delete", args: "", summary: "Delete selected object" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last stencil edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone edit" },
    CommandSpec { verb: "layer", args: "<cut|score|engrave|bridge>", summary: "Set active operation layer" },
    CommandSpec { verb: "layer.vis", args: "<cut|score|engrave|bridge> <on|off|toggle>", summary: "Toggle layer visibility" },
    CommandSpec { verb: "islands", args: "", summary: "Run floating island analysis" },
    CommandSpec { verb: "auto_bridge", args: "", summary: "Auto-bridge all floating islands" },
    CommandSpec { verb: "bridge.width", args: "<+N|-N|=N|min|max>", summary: "Adjust bridge width (2..16 mm)" },
    CommandSpec { verb: "bridge.clear", args: "", summary: "Remove all bridge bars" },
    CommandSpec { verb: "mirror", args: "<on|off|toggle>", summary: "Toggle HTV horizontal mirror" },
    CommandSpec { verb: "reg_marks", args: "<on|off|toggle>", summary: "Toggle corner registration marks" },
    CommandSpec { verb: "weeding_box", args: "<on|off|toggle>", summary: "Toggle vinyl weeding box" },
    CommandSpec { verb: "snap", args: "<on|off|toggle>", summary: "Toggle grid snap" },
    CommandSpec { verb: "units", args: "<mm|in|toggle>", summary: "Switch measurement units" },
    CommandSpec { verb: "mat", args: "<200|300|mm>", summary: "Set cutting mat size in mm" },
    CommandSpec { verb: "text", args: "<TEXT>", summary: "Set stencil letter or engrave text" },
    CommandSpec { verb: "tab", args: "<stencil|trace|export>", summary: "Switch inspector tab" },
    CommandSpec { verb: "objects.scroll", args: "<up|down|top|bottom|+N|-N>", summary: "Scroll object list" },
    CommandSpec { verb: "trace", args: "<demo|load [path=<P>]|threshold=<N>|invert=<on|off>>", summary: "Trace raster image to contours" },
    CommandSpec { verb: "path", args: "<BASE_PATH>", summary: "Set export output base path" },
    CommandSpec { verb: "export", args: "<svg|dxf|gcode|pdf|all>", summary: "Export cutting files to /home" },
    CommandSpec { verb: "help", args: "", summary: "List available commands in status" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema summary" },
    CommandSpec { verb: "status", args: "", summary: "Refresh mat & island telemetry" },
];

/// Effective clamped scroll offset into the topmost-first object list.
pub fn obj_scroll_start(doc: &StencilDoc) -> usize {
    let max_scroll = doc.items.len().saturating_sub(MAX_VISIBLE_OBJECTS);
    doc.obj_scroll.min(max_scroll)
}

/// Map visual object row `row` (topmost-first, scrolled by `obj_scroll`) to `StencilItem::id`.
pub fn item_id_for_row(doc: &StencilDoc, row: usize) -> Option<u32> {
    let start = obj_scroll_start(doc);
    let rev = doc.items.len().checked_sub(1 + start + row)?;
    doc.items.get(rev).map(|it| it.id)
}

pub fn visible_object_count(doc: &StencilDoc) -> usize {
    let start = obj_scroll_start(doc);
    doc.items.len().saturating_sub(start).min(MAX_VISIBLE_OBJECTS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for StencilStudio Pro.
pub fn schema_json(doc: &StencilDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("stencilstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn push_checkbox_sv(tree: &mut SemanticTree, id: u32, rect: gui_core::Rect, label: &str, checked: bool) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_SET_VALUE;
    if checked {
        st |= ST_CHECKED;
    }
    tree.push(id, Role::Checkbox, st, rect, label, "");
}

/// Build the complete bounded (`<= 120` nodes, `50+` interactive controls) Semantic Control v3 tree.
pub fn build_semantic_tree(doc: &StencilDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();
    let has_islands = !doc.report.floating_islands.is_empty();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} objs | {} islands | {} | {}",
        doc.items.len(),
        doc.report.floating_islands.len(),
        doc.tool.short_label(),
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "StencilStudio Control", &ctl_summary);

    // 1. Top Toolbar (19 interactive controls)
    tree.button(NID_NEW_MAT, layout::tb_new_rect(), "New Blank Cutting Mat", true, false);
    tree.button(NID_LOAD_DEMO, layout::tb_demo_rect(), "Load Botanical Badge Demo", true, false);
    tree.button(NID_OPEN_IMAGE, layout::tb_open_img_rect(), "Open Image for Trace", true, doc.inspector_tab == InspectorTab::Trace);
    tree.button(NID_EXPORT_SVG, layout::tb_svg_rect(), "Export SVG Cutting File", true, false);
    tree.button(NID_EXPORT_DXF, layout::tb_dxf_rect(), "Export ASCII DXF", true, false);
    tree.button(NID_EXPORT_GCODE, layout::tb_gcode_rect(), "Export Laser/Plotter G-Code", true, false);
    tree.button(NID_EXPORT_PDF, layout::tb_pdf_rect(), "Export 1:1 Print Template PDF", true, false);

    tree.button(NID_UNDO, layout::tb_undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::tb_redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DUP, layout::tb_dup_rect(), "Duplicate Selected", has_sel, false);
    tree.button(NID_DEL, layout::tb_del_rect(), "Delete Selected", has_sel, false);

    tree.button(NID_RUN_ISLAND_CHECK, layout::tb_check_rect(), "Run Island Check", true, false);
    tree.button(NID_AUTO_BRIDGE_ALL, layout::tb_auto_bridge_rect(), "Auto-Bridge All Islands", true, has_islands);

    push_checkbox_sv(&mut tree, NID_MIRROR_VINYL, layout::tb_mirror_rect(), "Mirror Vinyl Horizontal (HTV)", doc.mirrored_htv);
    push_checkbox_sv(&mut tree, NID_REG_MARKS, layout::tb_reg_rect(), "Corner Registration Marks", doc.registration_marks);
    push_checkbox_sv(&mut tree, NID_WEEDING_BOX, layout::tb_weed_rect(), "Weeding Box Border", doc.weeding_box);
    push_checkbox_sv(&mut tree, NID_SNAP_GRID, layout::tb_snap_rect(), "Snap to Grid", doc.snap_grid);
    tree.button(
        NID_UNITS_TOGGLE,
        layout::tb_units_rect(),
        if doc.units == UnitMode::Mm { "Units: Millimeters (mm)" } else { "Units: Inches (in)" },
        true,
        doc.units == UnitMode::Inch,
    );
    tree.button(NID_ROT15, layout::tb_rot15_rect(), "Rotate Selected +15 deg", has_sel, false);

    // 2. Left Tool & Operation Layer Rail (23 interactive controls incl. Bridge Width slider)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + (i as u32), layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    let quick_lbl = format!("Quick Add: {}", doc.tool.name());
    tree.button(NID_QUICK_ADD, layout::quick_add_rect(), &quick_lbl, true, false);
    tree.button(NID_SCALE_DOWN, layout::scale_down_rect(), "Scale Down 0.85x", has_sel, false);
    tree.button(NID_SCALE_UP, layout::scale_up_rect(), "Scale Up 1.15x", has_sel, false);

    for (i, layer) in OpLayer::ALL.iter().copied().enumerate() {
        let lbl = format!("Layer: {}", layer.name());
        tree.button(
            NID_OP_LAYER_BASE + (i as u32),
            layout::op_layer_rect(i),
            &lbl,
            true,
            doc.active_layer == layer,
        );
    }

    let bw_val = format!("{:.0}mm", doc.bridge_width_mm);
    tree.slider(NID_BRIDGE_W_SLIDER, layout::bridge_w_label_rect(), "Bridge Width", &bw_val, true, false);
    tree.button(NID_BRIDGE_W_DOWN, layout::bridge_w_down_rect(), "Decrease Bridge Width", doc.bridge_width_mm > 2.0, false);
    tree.button(NID_BRIDGE_W_UP, layout::bridge_w_up_rect(), "Increase Bridge Width", doc.bridge_width_mm < 16.0, false);
    tree.button(NID_MAT_300, layout::mat_300_rect(), "Mat Size 300x300 mm", true, libm::fabsf(doc.mat_w_mm - 300.0) < 1.0);
    tree.button(NID_MAT_200, layout::mat_200_rect(), "Mat Size 200x200 mm", true, libm::fabsf(doc.mat_w_mm - 200.0) < 1.0);
    tree.button(NID_CLEAR_BRIDGES, layout::clear_bridges_rect(), "Clear All Bridges", true, false);

    // 3. Right Inspector Tabs (3 interactive tabs)
    tree.tab(NID_TAB_STENCIL, layout::tab_stencil_rect(), "Stencil & Islands", doc.inspector_tab == InspectorTab::Stencil, false);
    tree.tab(NID_TAB_TRACE, layout::tab_trace_rect(), "Image Trace", doc.inspector_tab == InspectorTab::Trace, false);
    tree.tab(NID_TAB_EXPORT, layout::tab_export_rect(), "Plotter Export", doc.inspector_tab == InspectorTab::Export, false);

    match doc.inspector_tab {
        InspectorTab::Stencil => {
            let isl_val = if has_islands {
                format!(
                    "{} FLOATING ISLAND(S) | {} bridged | {} cut loops",
                    doc.report.floating_islands.len(),
                    doc.report.bridged_islands,
                    doc.report.total_cut_loops
                )
            } else {
                format!(
                    "PASS: 0 floating islands | {} bridged | {} cut loops",
                    doc.report.bridged_islands, doc.report.total_cut_loops
                )
            };
            tree.label_val(NID_ISLAND_CARD, layout::island_card_rect(), "Island Checker", &isl_val);
            tree.button(NID_INSP_CHECK, layout::insp_check_rect(), "Inspect Islands", true, false);
            tree.button(NID_INSP_AUTO_BRIDGE, layout::insp_auto_bridge_rect(), "Auto-Bridge All", true, has_islands);

            for (i, layer) in OpLayer::ALL.iter().copied().enumerate() {
                let lbl = format!("Show {} Layer", layer.name());
                push_checkbox_sv(&mut tree, NID_LAYER_VIS_BASE + (i as u32), layout::layer_vis_rect(i), &lbl, doc.layer_visible[i]);
            }

            let start = obj_scroll_start(doc);
            let vis = visible_object_count(doc);
            let obj_list_val = if doc.items.is_empty() {
                String::from("0 objects")
            } else {
                format!("{} total (rows {}-{})", doc.items.len(), start + 1, start + vis)
            };
            tree.button(
                NID_OBJ_SCROLL_UP,
                layout::obj_scroll_up_rect(),
                "Scroll Objects Up",
                start > 0,
                false,
            );
            tree.button(
                NID_OBJ_SCROLL_DOWN,
                layout::obj_scroll_down_rect(),
                "Scroll Objects Down",
                start + vis < doc.items.len(),
                false,
            );
            tree.scrollarea(
                NID_OBJECTS_LIST,
                layout::object_list_rect(),
                "Objects List",
                &obj_list_val,
            );

            for row in 0..vis {
                let rev = doc.items.len() - 1 - (start + row);
                let it = &doc.items[rev];
                let is_island = doc.report.floating_islands.iter().any(|f| f.shape_id == it.id);
                let val = if is_island {
                    format!("{} [ISLAND!]", it.layer.short())
                } else {
                    format!("{} ({})", it.layer.short(), it.type_name())
                };
                tree.list_item_in(
                    NID_OBJECT_ROW_BASE + (row as u32),
                    NID_OBJECTS_LIST,
                    layout::object_row_rect(row),
                    &it.name,
                    &val,
                    doc.selected == Some(it.id),
                );
            }

            let sel_val = if let Some(it) = doc.selected_item() {
                let bb = it.bbox();
                format!(
                    "{} [{}] {}x{} rot:{:.0}d",
                    it.name,
                    it.layer.short(),
                    doc.units.format_len(bb.width()),
                    doc.units.format_len(bb.height()),
                    it.rotation_deg
                )
            } else {
                String::from("No shape selected")
            };
            tree.label_val(NID_SELECTION_INFO, layout::selection_info_rect(), "Selected", &sel_val);

            tree.textbox(
                NID_TEXT_INPUT,
                layout::text_input_rect(),
                "Stencil Letter / Engrave Text",
                doc.selected_text_or_draft(),
                doc.focus == FocusField::TextInput,
            );

            let tele = format!(
                "Cut:{} Score:{} Eng:{} Est:{}",
                doc.units.format_len(doc.report.cut_length_mm),
                doc.units.format_len(doc.report.score_length_mm),
                doc.units.format_len(doc.report.engrave_length_mm),
                doc.report.format_time()
            );
            tree.label_val(NID_TELEMETRY_CARD, layout::telemetry_card_rect(), "Cut Telemetry", &tele);

            tree.textbox(
                NID_OUTPUT_PATH,
                layout::output_path_quick_rect(),
                "Export Base Path",
                &doc.output_base_path,
                doc.focus == FocusField::OutputPath,
            );
        }
        InspectorTab::Trace => {
            tree.textbox(
                NID_IMAGE_PATH,
                layout::image_path_input_rect(),
                "Image Path (.png/.bmp/.ppm)",
                &doc.image_path,
                doc.focus == FocusField::ImagePath,
            );
            tree.button(NID_TRACE_LOAD, layout::trace_load_rect(), "Load & Trace Image", true, false);
            tree.button(NID_TRACE_DEMO, layout::trace_demo_rect(), "Run Demo Image Trace", true, false);
            tree.button(NID_TRACE_THR_DOWN, layout::trace_thr_down_rect(), "Lower Threshold (-16)", doc.trace_threshold > 16, false);
            let thr_val = format!("{}", doc.trace_threshold);
            tree.slider(NID_TRACE_THR_SLIDER, layout::trace_thr_slider_rect(), "Trace Threshold", &thr_val, true, false);
            tree.button(NID_TRACE_THR_UP, layout::trace_thr_up_rect(), "Raise Threshold (+16)", doc.trace_threshold < 240, false);
            push_checkbox_sv(&mut tree, NID_TRACE_INVERT, layout::trace_invert_rect(), "Invert Threshold Mask", doc.trace_invert);
            tree.button(NID_TRACE_REFRESH, layout::trace_refresh_rect(), "Refresh /home Images", true, false);
            tree.label_val(NID_TRACE_SUMMARY, layout::trace_summary_rect(), "Trace Status", &doc.last_trace_summary);

            let vis = doc.home_images.len().min(MAX_VISIBLE_FILES);
            let list_val = format!("{} images", doc.home_images.len());
            tree.list(NID_IMAGE_FILES_LIST, layout::image_files_list_rect(), "Home Images", &list_val);
            for row in 0..vis {
                let path = &doc.home_images[row];
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item_in(
                    NID_IMAGE_FILE_ROW_BASE + (row as u32),
                    NID_IMAGE_FILES_LIST,
                    layout::image_file_row_rect(row),
                    fname,
                    path,
                    doc.image_path == *path,
                );
            }
        }
        InspectorTab::Export => {
            tree.textbox(
                NID_OUTPUT_PATH,
                layout::export_path_input_rect(),
                "Export Base Path",
                &doc.output_base_path,
                doc.focus == FocusField::OutputPath,
            );
            tree.button(NID_EXPORT_TAB_SVG, layout::export_tab_svg_rect(), "Save Cutting SVG (mm)", true, false);
            tree.button(NID_EXPORT_TAB_DXF, layout::export_tab_dxf_rect(), "Save ASCII DXF", true, false);
            tree.button(NID_EXPORT_TAB_GCODE, layout::export_tab_gcode_rect(), "Save CNC G-Code", true, false);
            tree.button(NID_EXPORT_TAB_PDF, layout::export_tab_pdf_rect(), "Save 1:1 Print PDF", true, false);
            tree.button(NID_EXPORT_TAB_ALL, layout::export_tab_all_rect(), "Export All 4 Formats", true, false);
            tree.button(NID_EXPORT_TAB_REFRESH, layout::export_tab_refresh_rect(), "Refresh /home", true, false);
            let spec = format!(
                "Cut:{:.0}mm/m S1000 | Score:{:.0} S550 | Eng:{:.0} S350 | Est:{}",
                crate::engine::CUT_FEED_MM_MIN,
                crate::engine::SCORE_FEED_MM_MIN,
                crate::engine::ENGRAVE_FEED_MM_MIN,
                doc.report.format_time()
            );
            tree.label_val(NID_EXPORT_SPEC, layout::export_spec_rect(), "Laser/Plotter Spec", &spec);

            let vis = doc.home_exports.len().min(MAX_VISIBLE_FILES);
            let list_val = format!("{} files", doc.home_exports.len());
            tree.list(NID_EXPORT_FILES_LIST, layout::export_files_list_rect(), "Home Exports", &list_val);
            for row in 0..vis {
                let path = &doc.home_exports[row];
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item_in(
                    NID_EXPORT_FILE_ROW_BASE + (row as u32),
                    NID_EXPORT_FILES_LIST,
                    layout::export_file_row_rect(row),
                    fname,
                    path,
                    false,
                );
            }
        }
    }

    // 4. Center Cutting Mat Canvas (`Role::Canvas`) & Bottom Status Bar (2 nodes)
    let mat_val = format!(
        "{:.0}x{:.0}{} | {} objs | Islands:{} | Cut:{:.1}mm | Est:{} | HTV:{}",
        if doc.units == UnitMode::Mm { doc.mat_w_mm } else { doc.mat_w_mm / 25.4 },
        if doc.units == UnitMode::Mm { doc.mat_h_mm } else { doc.mat_h_mm / 25.4 },
        doc.units.suffix(),
        doc.items.len(),
        doc.report.floating_islands.len(),
        doc.report.cut_length_mm,
        doc.report.format_time(),
        if doc.mirrored_htv { "MIRROR" } else { "STD" }
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CUTTING_MAT,
        Role::Canvas,
        canvas_st,
        VIEWPORT_RECT,
        "Cutting Mat Workspace",
        &mat_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_bool_arg(s: &str) -> Option<bool> {
    let t = s.trim();
    if verb_eq(t, "on") || verb_eq(t, "true") || t == "1" || verb_eq(t, "yes") {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || t == "0" || verb_eq(t, "no") {
        Some(false)
    } else {
        None
    }
}

fn handle_bridge_width_adjust(doc: &mut StencilDoc, raw: &str) -> SemanticOutcome {
    let clean = raw
        .trim()
        .strip_suffix("mm")
        .or_else(|| raw.trim().strip_suffix("MM"))
        .unwrap_or(raw.trim())
        .trim();
    let cur = libm::roundf(doc.bridge_width_mm) as i32;
    let Some(next) = parse_adjust_delta(clean, cur, 1, 2, 16) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_bridge_width(next as f32);
    SemanticOutcome::Ok
}

fn handle_threshold_adjust(doc: &mut StencilDoc, raw: &str) -> SemanticOutcome {
    let Some(next) = parse_adjust_delta(raw.trim(), doc.trace_threshold as i32, 16, 16, 240) else {
        return SemanticOutcome::Unsupported;
    };
    doc.trace_threshold = next as u8;
    doc.status = format!("Trace threshold: {}", doc.trace_threshold);
    SemanticOutcome::Ok
}

fn handle_objects_scroll(doc: &mut StencilDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.items.len().saturating_sub(MAX_VISIBLE_OBJECTS);
    if verb_eq(s, "up") {
        doc.scroll_objects(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_objects(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_objects(-(MAX_VISIBLE_OBJECTS as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_objects(MAX_VISIBLE_OBJECTS as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.obj_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.obj_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, doc.obj_scroll as i32, 1, 0, max_scroll as i32) {
        doc.obj_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Objects scroll {}/{}", doc.obj_scroll, max_scroll);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `StencilDoc` & `FsBackend`.
pub fn execute_command(
    doc: &mut StencilDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "new") {
        doc.new_blank_mat();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "new", "mat", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "demo") {
        doc.load_botanical_starter();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "demo", "mat", &format!("{} objs", doc.items.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let (tok, _) = parse_command_line(args);
        let Some(t) = Tool::from_name(tok) else {
            doc.sem_log.log_error(0, NID_APP_CTL, "cmd.tool", tok, "unknown tool");
            return SemanticOutcome::Unsupported;
        };
        doc.tool = t;
        doc.focus = FocusField::None;
        doc.status = format!("Tool: {}", t.name());
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "tool", t.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "add") {
        let (first, rest) = parse_command_line(args);
        let (shape_str, kv) = if first.contains('=') {
            (parse_kv_arg(args, "kind").unwrap_or("rect"), args)
        } else if first.is_empty() {
            (doc.tool.short_label(), "")
        } else {
            (first, rest)
        };
        let Some(tool) = Tool::from_name(shape_str) else {
            doc.sem_log.log_error(0, NID_APP_CTL, "cmd.add", shape_str, "unknown shape");
            return SemanticOutcome::Unsupported;
        };
        let x_opt = parse_kv_arg(kv, "x").and_then(|v| v.parse::<f32>().ok());
        let y_opt = parse_kv_arg(kv, "y").and_then(|v| v.parse::<f32>().ok());
        let w_opt = parse_kv_arg(kv, "w").and_then(|v| v.parse::<f32>().ok());
        let h_opt = parse_kv_arg(kv, "h").and_then(|v| v.parse::<f32>().ok());
        let r_opt = parse_kv_arg(kv, "r").and_then(|v| v.parse::<f32>().ok());
        let ang = parse_kv_arg(kv, "angle").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        let txt = parse_kv_arg(kv, "text");

        let id = if x_opt.is_some() || y_opt.is_some() || w_opt.is_some() || h_opt.is_some() || r_opt.is_some() || txt.is_some() {
            doc.add_parametric_item(
                tool,
                x_opt.unwrap_or(doc.mat_w_mm * 0.5),
                y_opt.unwrap_or(doc.mat_h_mm * 0.5),
                w_opt,
                h_opt,
                r_opt,
                ang,
                txt,
            )
        } else {
            doc.add_quick_item(tool)
        };
        if id == 0 {
            doc.sem_log.log_error(0, NID_APP_CTL, "cmd.add", shape_str, "item limit");
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "add", shape_str, &format!("id={}", id));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "select") {
        let a = args.trim();
        if verb_eq(a, "none") {
            doc.selected = None;
            doc.status = String::from("Selection cleared");
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "select", "none", "ok");
            return SemanticOutcome::Ok;
        }
        if let Some(id_s) = parse_kv_arg(a, "id") {
            let Ok(id) = id_s.parse::<u32>() else {
                return SemanticOutcome::Unsupported;
            };
            if doc.items.iter().any(|it| it.id == id) {
                doc.selected = Some(id);
                if let Some(it) = doc.selected_item() {
                    doc.status = format!("Selected {} [{}]", it.name, it.layer.short());
                }
                doc.sem_log.log_cmd(0, LogActor::Agent, 0, "select", &format!("id={}", id), "ok");
                return SemanticOutcome::Ok;
            }
            return SemanticOutcome::Unsupported;
        }
        let Ok(list_idx) = a.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let Some(rev) = doc.items.len().checked_sub(1 + list_idx) else {
            return SemanticOutcome::Unsupported;
        };
        let id = doc.items[rev].id;
        doc.selected = Some(id);
        if let Some(it) = doc.selected_item() {
            doc.status = format!("Selected {} [{}]", it.name, it.layer.short());
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "select", &format!("idx={}", list_idx), &format!("id={}", id));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "move") {
        let dx_s = parse_kv_arg(args, "dx");
        let dy_s = parse_kv_arg(args, "dy");
        if dx_s.is_none() && dy_s.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = match dx_s {
            Some(v) => match v.parse::<f32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0.0,
        };
        let dy = match dy_s {
            Some(v) => match v.parse::<f32>() {
                Ok(n) => n,
                Err(_) => return SemanticOutcome::Unsupported,
            },
            None => 0.0,
        };
        return if doc.nudge_selected(dx, dy) {
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "move", "item", &format!("dx={:.1} dy={:.1}", dx, dy));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "rotate") {
        let a = args.trim();
        let delta = if a.is_empty() {
            15.0
        } else if let Ok(v) = a.parse::<f32>() {
            v
        } else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.rotate_selected(delta) {
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "rotate", "item", &format!("{:.0}deg", delta));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "scale") {
        let a = args.trim();
        let factor = if verb_eq(a, "up") || a == "+" {
            1.15
        } else if verb_eq(a, "down") || a == "-" {
            0.85
        } else if let Ok(f) = a.parse::<f32>() {
            if f <= 0.05 || f > 10.0 {
                return SemanticOutcome::Unsupported;
            }
            f
        } else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.scale_selected(factor) {
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "scale", "item", &format!("x{:.2}", factor));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "dup") || verb_eq(verb, "duplicate") {
        let _ = doc.duplicate_selected();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "dup", "item", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "delete") || verb_eq(verb, "del") {
        let _ = doc.delete_selected();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "delete", "item", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        let _ = doc.undo();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "undo", "mat", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        let _ = doc.redo();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "redo", "mat", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer") {
        let Some(layer) = OpLayer::from_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_active_layer(layer);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "layer", layer.name(), "active");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.vis") {
        let (layer_tok, state_tok) = parse_command_line(args);
        let Some(layer) = OpLayer::from_name(layer_tok) else {
            return SemanticOutcome::Unsupported;
        };
        let st = state_tok.trim();
        if st.is_empty() || verb_eq(st, "toggle") {
            doc.toggle_layer_visible(layer);
        } else if let Some(want) = parse_bool_arg(st) {
            if doc.layer_visible[layer.index()] != want {
                doc.toggle_layer_visible(layer);
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "layer.vis", layer.name(), if doc.layer_visible[layer.index()] { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "islands") || verb_eq(verb, "check") {
        let n = doc.run_island_check();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "islands", "checker", &format!("{} floating", n));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "auto_bridge") || verb_eq(verb, "autobridge") {
        let added = doc.auto_bridge_all();
        doc.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "auto_bridge",
            "bridges",
            &format!("+{} bars, {} islands", added, doc.report.floating_islands.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "bridge.width") {
        let out = handle_bridge_width_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "bridge.width", "bridges", &format!("{:.0}mm", doc.bridge_width_mm));
        }
        return out;
    }

    if verb_eq(verb, "bridge.clear") {
        let n = doc.clear_all_bridges();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "bridge.clear", "bridges", &format!("removed {}", n));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mirror") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.mirror_horizontal();
        } else if let Some(want) = parse_bool_arg(a) {
            if doc.mirrored_htv != want {
                doc.mirror_horizontal();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "mirror", "htv", if doc.mirrored_htv { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "reg_marks") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.registration_marks = !doc.registration_marks;
        } else if let Some(want) = parse_bool_arg(a) {
            doc.registration_marks = want;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = String::from(if doc.registration_marks {
            "Corner Registration Marks ON"
        } else {
            "Corner Registration Marks OFF"
        });
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "reg_marks", "mat", if doc.registration_marks { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "weeding_box") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.weeding_box = !doc.weeding_box;
        } else if let Some(want) = parse_bool_arg(a) {
            doc.weeding_box = want;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.recompute_analysis();
        doc.status = String::from(if doc.weeding_box {
            "Weeding Box Border ON"
        } else {
            "Weeding Box Border OFF"
        });
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "weeding_box", "mat", if doc.weeding_box { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "snap") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.snap_grid = !doc.snap_grid;
        } else if let Some(want) = parse_bool_arg(a) {
            doc.snap_grid = want;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = String::from(if doc.snap_grid { "Grid Snap ON" } else { "Grid Snap OFF" });
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "snap", "mat", if doc.snap_grid { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "units") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.units = match doc.units {
                UnitMode::Mm => UnitMode::Inch,
                UnitMode::Inch => UnitMode::Mm,
            };
        } else if verb_eq(a, "mm") {
            doc.units = UnitMode::Mm;
        } else if verb_eq(a, "in") || verb_eq(a, "inch") || verb_eq(a, "inches") {
            doc.units = UnitMode::Inch;
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = format!("Units switched to {}", doc.units.suffix());
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "units", "mat", doc.units.suffix());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mat") {
        let clean = args.trim().strip_suffix("mm").unwrap_or(args.trim()).trim();
        let Ok(sz) = clean.parse::<f32>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(100.0..=600.0).contains(&sz) {
            return SemanticOutcome::Unsupported;
        }
        doc.set_mat_size(sz);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "mat", "size", &format!("{:.0}mm", sz));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "text") {
        let t = args.trim().trim_matches('"');
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_text_or_letter(t);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "text", "stencil", t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let Some(t) = InspectorTab::from_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.inspector_tab = t;
        if t != InspectorTab::Stencil {
            doc.refresh_home_files(fs);
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "tab", args.trim(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "objects.scroll") {
        let out = handle_objects_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "objects.scroll", "list", &format!("offset={}", doc.obj_scroll));
        }
        return out;
    }

    if verb_eq(verb, "trace") {
        let (sub, rest) = parse_command_line(args);
        if let Some(thr) = parse_kv_arg(args, "threshold") {
            let out = handle_threshold_adjust(doc, thr);
            if out == SemanticOutcome::Ok {
                doc.sem_log.log_cmd(0, LogActor::Agent, 0, "trace", "threshold", thr);
            }
            return out;
        }
        if let Some(inv) = parse_kv_arg(args, "invert") {
            let Some(want) = parse_bool_arg(inv) else {
                return SemanticOutcome::Unsupported;
            };
            doc.trace_invert = want;
            doc.status = String::from(if want { "Trace Mask: Inverted" } else { "Trace Mask: Normal" });
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "trace", "invert", inv);
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "demo") {
            let n = doc.run_demo_trace();
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "trace", "demo", &format!("{} contours", n));
            return SemanticOutcome::Ok;
        }
        if verb_eq(sub, "load") {
            let p = parse_kv_arg(rest, "path")
                .map(String::from)
                .unwrap_or_else(|| {
                    let t = rest.trim();
                    if t.is_empty() { doc.image_path.clone() } else { String::from(t) }
                });
            match doc.load_and_trace_image(fs, &p) {
                Ok(n) => {
                    doc.sem_log.log_file(0, LogActor::Agent, "trace.load", &p, &format!("{} contours", n));
                }
                Err(e) => {
                    doc.status = format!("Trace failed: {e}");
                    doc.sem_log.log_error(0, NID_TRACE_LOAD, "trace.load", &p, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "path") {
        let p = args.trim().trim_matches('"');
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.output_base_path = String::from(p);
        doc.status = format!("Export base path: {}", doc.output_base_path);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "path", "export", p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") || verb_eq(verb, "export_svg") {
        let fmt = if verb_eq(verb, "export_svg") {
            "svg"
        } else {
            let (tok, _) = parse_command_line(args);
            if tok.is_empty() { "svg" } else { tok }
        };
        if let Some(p) = parse_kv_arg(args, "path") {
            doc.output_base_path = String::from(p);
        }
        let base = doc.base_path();
        if verb_eq(fmt, "svg") {
            match doc.export_svg_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.svg", &p, "ok"),
                Err(e) => {
                    doc.status = format!("SVG export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_SVG, "export.svg", &base, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "dxf") {
            match doc.export_dxf_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.dxf", &p, "ok"),
                Err(e) => {
                    doc.status = format!("DXF export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_DXF, "export.dxf", &base, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "gcode") {
            match doc.export_gcode_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.gcode", &p, "ok"),
                Err(e) => {
                    doc.status = format!("G-Code export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_GCODE, "export.gcode", &base, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "pdf") {
            match doc.export_pdf_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.pdf", &p, "ok"),
                Err(e) => {
                    doc.status = format!("PDF export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_PDF, "export.pdf", &base, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "all") {
            match doc.export_all_to_fs(fs) {
                Ok(()) => doc.sem_log.log_file(0, LogActor::Agent, "export.all", &base, "svg+dxf+gcode+pdf"),
                Err(e) => {
                    doc.status = format!("Export all failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_TAB_ALL, "export.all", &base, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: new demo tool add select move rotate scale dup delete undo redo layer islands auto_bridge bridge.* mirror reg_marks weeding_box snap units mat text tab trace path export",
        );
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "help", "stencilstudio", "listed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "schema", "stencilstudio", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        doc.status = format!(
            "{:.0}x{:.0}{} | {} objs | Islands:{} | Bridged:{} | Cut:{} | Est:{}",
            doc.mat_w_mm,
            doc.mat_h_mm,
            doc.units.suffix(),
            doc.items.len(),
            doc.report.floating_islands.len(),
            doc.report.bridged_islands,
            doc.units.format_len(doc.report.cut_length_mm),
            doc.report.format_time()
        );
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "status", "stencilstudio", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(0, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against `StencilDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut StencilDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        // Root Command/Action Controller (NID_APP_CTL = 1)
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        NID_NEW_MAT if is_click => {
            doc.new_blank_mat();
            SemanticOutcome::Ok
        }
        NID_LOAD_DEMO if is_click => {
            doc.load_botanical_starter();
            SemanticOutcome::Ok
        }
        NID_OPEN_IMAGE if is_click => {
            doc.inspector_tab = InspectorTab::Trace;
            doc.refresh_home_files(fs);
            doc.status = format!("Image Trace: found {} image(s) in /home", doc.home_images.len());
            SemanticOutcome::Ok
        }
        NID_EXPORT_SVG | NID_EXPORT_TAB_SVG if is_click => {
            match doc.export_svg_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.svg", &p, "ok"),
                Err(e) => {
                    doc.status = format!("SVG export failed: {e}");
                    doc.sem_log.log_error(0, node_id, "export.svg", &doc.base_path(), &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_DXF | NID_EXPORT_TAB_DXF if is_click => {
            match doc.export_dxf_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.dxf", &p, "ok"),
                Err(e) => {
                    doc.status = format!("DXF export failed: {e}");
                    doc.sem_log.log_error(0, node_id, "export.dxf", &doc.base_path(), &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GCODE | NID_EXPORT_TAB_GCODE if is_click => {
            match doc.export_gcode_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.gcode", &p, "ok"),
                Err(e) => {
                    doc.status = format!("G-Code export failed: {e}");
                    doc.sem_log.log_error(0, node_id, "export.gcode", &doc.base_path(), &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF | NID_EXPORT_TAB_PDF if is_click => {
            match doc.export_pdf_to_fs(fs) {
                Ok(p) => doc.sem_log.log_file(0, LogActor::Agent, "export.pdf", &p, "ok"),
                Err(e) => {
                    doc.status = format!("PDF export failed: {e}");
                    doc.sem_log.log_error(0, node_id, "export.pdf", &doc.base_path(), &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_TAB_ALL if is_click => {
            match doc.export_all_to_fs(fs) {
                Ok(()) => doc.sem_log.log_file(0, LogActor::Agent, "export.all", &doc.base_path(), "4 formats"),
                Err(e) => {
                    doc.status = format!("Export all failed: {e}");
                    doc.sem_log.log_error(0, node_id, "export.all", &doc.base_path(), &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_TAB_REFRESH | NID_TRACE_REFRESH if is_click => {
            doc.refresh_home_files(fs);
            doc.status = format!(
                "Refreshed /home: {} image(s), {} export(s)",
                doc.home_images.len(),
                doc.home_exports.len()
            );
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
        NID_RUN_ISLAND_CHECK | NID_INSP_CHECK if is_click => {
            doc.run_island_check();
            SemanticOutcome::Ok
        }
        NID_AUTO_BRIDGE_ALL | NID_INSP_AUTO_BRIDGE if is_click => {
            doc.auto_bridge_all();
            SemanticOutcome::Ok
        }
        NID_MIRROR_VINYL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.mirror_horizontal();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if doc.mirrored_htv != want {
                        doc.mirror_horizontal();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_REG_MARKS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.registration_marks = !doc.registration_marks;
                doc.status = String::from(if doc.registration_marks {
                    "Corner Registration Marks ON"
                } else {
                    "Corner Registration Marks OFF"
                });
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    doc.registration_marks = want;
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_WEEDING_BOX => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.weeding_box = !doc.weeding_box;
                doc.recompute_analysis();
                doc.status = String::from(if doc.weeding_box {
                    "Weeding Box Border ON"
                } else {
                    "Weeding Box Border OFF"
                });
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    doc.weeding_box = want;
                    doc.recompute_analysis();
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SNAP_GRID => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.snap_grid = !doc.snap_grid;
                doc.status = String::from(if doc.snap_grid { "Grid Snap ON" } else { "Grid Snap OFF" });
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    doc.snap_grid = want;
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_UNITS_TOGGLE if is_toggle => {
            doc.units = match doc.units {
                UnitMode::Mm => UnitMode::Inch,
                UnitMode::Inch => UnitMode::Mm,
            };
            doc.status = format!("Units switched to {}", doc.units.suffix());
            SemanticOutcome::Ok
        }
        NID_ROT15 if is_click => {
            doc.rotate_selected(15.0);
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            let t = Tool::from_index((id - NID_TOOL_BASE) as usize);
            doc.tool = t;
            doc.status = format!("Tool: {}", t.name());
            SemanticOutcome::Ok
        }
        NID_QUICK_ADD if is_click => {
            let t = doc.tool;
            doc.add_quick_item(t);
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
        id if (NID_OP_LAYER_BASE..NID_OP_LAYER_BASE + OpLayer::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let layer = OpLayer::from_index((id - NID_OP_LAYER_BASE) as usize);
            doc.set_active_layer(layer);
            SemanticOutcome::Ok
        }
        NID_BRIDGE_W_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_bridge_width_adjust(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BRIDGE_W_DOWN if is_click => {
            doc.adjust_bridge_width(-1.0);
            SemanticOutcome::Ok
        }
        NID_BRIDGE_W_UP if is_click => {
            doc.adjust_bridge_width(1.0);
            SemanticOutcome::Ok
        }
        NID_MAT_300 if is_click => {
            doc.set_mat_size(300.0);
            SemanticOutcome::Ok
        }
        NID_MAT_200 if is_click => {
            doc.set_mat_size(200.0);
            SemanticOutcome::Ok
        }
        NID_CLEAR_BRIDGES if is_click => {
            doc.clear_all_bridges();
            SemanticOutcome::Ok
        }
        NID_TAB_STENCIL if is_click => {
            doc.inspector_tab = InspectorTab::Stencil;
            SemanticOutcome::Ok
        }
        NID_TAB_TRACE if is_click => {
            doc.inspector_tab = InspectorTab::Trace;
            doc.refresh_home_files(fs);
            SemanticOutcome::Ok
        }
        NID_TAB_EXPORT if is_click => {
            doc.inspector_tab = InspectorTab::Export;
            doc.refresh_home_files(fs);
            SemanticOutcome::Ok
        }
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + 4).contains(&id) => {
            let layer = OpLayer::from_index((id - NID_LAYER_VIS_BASE) as usize);
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    doc.toggle_layer_visible(layer);
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                    Some(want) => {
                        if doc.layer_visible[layer.index()] != want {
                            doc.toggle_layer_visible(layer);
                        }
                        SemanticOutcome::Ok
                    }
                    None => SemanticOutcome::Unsupported,
                },
                SemanticAction::Focus => SemanticOutcome::Ok,
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_OBJECTS_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_objects_scroll(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_OBJ_SCROLL_UP if is_click => {
            doc.scroll_objects(-3);
            SemanticOutcome::Ok
        }
        NID_OBJ_SCROLL_DOWN if is_click => {
            doc.scroll_objects(3);
            SemanticOutcome::Ok
        }
        id if (NID_OBJECT_ROW_BASE..NID_OBJECT_ROW_BASE + MAX_VISIBLE_OBJECTS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_objects_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
            let row = (id - NID_OBJECT_ROW_BASE) as usize;
            if let Some(item_id) = item_id_for_row(doc, row) {
                doc.selected = Some(item_id);
                if let Some(it) = doc.selected_item() {
                    doc.status = format!("Selected {} [{}]", it.name, it.layer.short());
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_TEXT_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_text_or_letter(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TextInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_OUTPUT_PATH => match action {
            SemanticAction::SetValue(v) => {
                doc.output_base_path = String::from(v.trim());
                doc.status = format!("Export base path: {}", doc.output_base_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::OutputPath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_IMAGE_PATH => match action {
            SemanticAction::SetValue(v) => {
                doc.image_path = String::from(v.trim());
                doc.status = format!("Image path: {}", doc.image_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::ImagePath;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACE_LOAD if is_click => {
            let p = doc.image_path.clone();
            match doc.load_and_trace_image(fs, &p) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "trace.load", &p, &format!("{} contours", n)),
                Err(e) => {
                    doc.status = format!("Trace failed: {e}");
                    doc.sem_log.log_error(0, NID_TRACE_LOAD, "trace.load", &p, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_TRACE_DEMO if is_click => {
            doc.run_demo_trace();
            SemanticOutcome::Ok
        }
        NID_TRACE_THR_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_threshold_adjust(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_TRACE_THR_DOWN if is_click => {
            doc.trace_threshold = doc.trace_threshold.saturating_sub(16).max(16);
            doc.status = format!("Trace threshold: {}", doc.trace_threshold);
            SemanticOutcome::Ok
        }
        NID_TRACE_THR_UP if is_click => {
            doc.trace_threshold = doc.trace_threshold.saturating_add(16).min(240);
            doc.status = format!("Trace threshold: {}", doc.trace_threshold);
            SemanticOutcome::Ok
        }
        NID_TRACE_INVERT => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.trace_invert = !doc.trace_invert;
                doc.status = String::from(if doc.trace_invert {
                    "Trace Mask: Inverted"
                } else {
                    "Trace Mask: Normal (Dark = Cut)"
                });
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    doc.trace_invert = want;
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_IMAGE_FILE_ROW_BASE..NID_IMAGE_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32)
            .contains(&id)
            && is_click =>
        {
            let row = (id - NID_IMAGE_FILE_ROW_BASE) as usize;
            if let Some(path) = doc.home_images.get(row).cloned() {
                match doc.load_and_trace_image(fs, &path) {
                    Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "trace.load", &path, &format!("{} contours", n)),
                    Err(e) => {
                        doc.status = format!("Trace failed: {e}");
                        doc.sem_log.log_error(0, id, "trace.load", &path, &e);
                    }
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_EXPORT_FILE_ROW_BASE..NID_EXPORT_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32)
            .contains(&id)
            && is_click =>
        {
            let row = (id - NID_EXPORT_FILE_ROW_BASE) as usize;
            if let Some(path) = doc.home_exports.get(row).cloned() {
                doc.output_base_path = path.clone();
                doc.status = format!("Selected file path: {path}");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CUTTING_MAT => match action {
            SemanticAction::Invoke => {
                let t = doc.tool;
                doc.add_quick_item(t);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Scroll(arg) => handle_objects_scroll(doc, arg),
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "inc") || s.starts_with('+') {
                    if doc.scale_selected(1.15) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                } else if verb_eq(s, "dec") || s.starts_with('-') {
                    if doc.scale_selected(0.85) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_ISLAND_CARD | NID_SELECTION_INFO | NID_TELEMETRY_CARD | NID_TRACE_SUMMARY
        | NID_EXPORT_SPEC | NID_IMAGE_FILES_LIST | NID_EXPORT_FILES_LIST | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
