//! CADStudio Pro — OS-Native Semantic UI v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router across host and bare-metal FreeModOS.
//!
//! Exposes `NID_APP_CTL` (`id=1`), `Role::Canvas` CAD blueprint viewport, `Role::Slider`
//! grid-step control, `Role::ScrollArea` layer/file containers with `parent_id` links,
//! 55+ labeled interactive controls with `CAP_*` bits, and complete zero-coordinate
//! drafting/layer/camera/DXF/SVG/PDF commands.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE,
    CAP_SCROLL, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::cad::{EntityKind, Pt};
use crate::engine::{now_ms, CadDoc, CadTool, FocusField, InspectorTab, GRID_STEPS_MM};
use crate::layout::{self, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, STATUS_RECT, VIEWPORT_RECT};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_NEW: u32 = 10;
pub const NID_LOAD_DXF: u32 = 11;
pub const NID_SAVE_DXF: u32 = 12;
pub const NID_EXPORT_SVG: u32 = 13;
pub const NID_EXPORT_PDF: u32 = 14;
pub const NID_UNDO: u32 = 15;
pub const NID_REDO: u32 = 16;
pub const NID_DEL: u32 = 17;
pub const NID_ZOOM_OUT: u32 = 18;
pub const NID_ZOOM_IN: u32 = 19;
pub const NID_ZOOM_FIT: u32 = 20;
pub const NID_OSNAP: u32 = 21;
pub const NID_ORTHO: u32 = 22;
pub const NID_GRID: u32 = 23;
pub const NID_COORD_HUD: u32 = 24;

pub const NID_TOOL_BASE: u32 = 30; // 30..=38 (9 CAD tools)
pub const NID_OSNAP_END: u32 = 40;
pub const NID_OSNAP_MID: u32 = 41;
pub const NID_OSNAP_CEN: u32 = 42;
pub const NID_GRID_DOWN: u32 = 43;
pub const NID_GRID_UP: u32 = 44;
pub const NID_FINISH_DRAFT: u32 = 45;
pub const NID_LOAD_SHOWCASE: u32 = 46;
pub const NID_GRID_STEP: u32 = 47;

pub const NID_TAB_LAYERS: u32 = 50;
pub const NID_TAB_FILES: u32 = 51;
pub const NID_ADD_LAYER: u32 = 52;
pub const NID_LAYERS_LIST: u32 = 53;
pub const NID_LAYER_VIS_BASE: u32 = 60;  // 60..=65 (parent=NID_LAYERS_LIST)
pub const NID_LAYER_LOCK_BASE: u32 = 70; // 70..=75 (parent=NID_LAYERS_LIST)
pub const NID_LAYER_ROW_BASE: u32 = 80;  // 80..=85 (parent=NID_LAYERS_LIST)

pub const NID_SELECTED_INFO: u32 = 90;
pub const NID_CLEAR_MEAS_OR_CLOSE: u32 = 91;
pub const NID_ADD_QUICK_ENTITY: u32 = 92;
pub const NID_TEXT_INPUT: u32 = 93;
pub const NID_FILENAME: u32 = 94;
pub const NID_INSP_SAVE_DXF: u32 = 95;
pub const NID_INSP_EXPORT_SVG: u32 = 96;
pub const NID_INSP_EXPORT_PDF: u32 = 97;

pub const NID_FILES_SAVE_DXF: u32 = 110;
pub const NID_FILES_LOAD_DXF: u32 = 111;
pub const NID_FILES_REFRESH: u32 = 112;
pub const NID_FILES_SVG: u32 = 113;
pub const NID_FILES_PDF: u32 = 114;
pub const NID_FILES_LIST: u32 = 115;
pub const NID_FILE_ROW_BASE: u32 = 120; // 120..=127 (parent=NID_FILES_LIST)

pub const NID_VIEWPORT: u32 = 140;
pub const NID_STATUS: u32 = 141;

/// Complete declarative Semantic Control v3 command surface for CADStudio Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tool",
        args: "<select|line|polyline|circle|arc|rect|dim|text|measure>",
        summary: "Select active CAD tool",
    },
    CommandSpec {
        verb: "draw.line",
        args: "x1=<mm> y1=<mm> x2=<mm> y2=<mm> [layer=<NAME>]",
        summary: "Draft LINE entity",
    },
    CommandSpec {
        verb: "draw.circle",
        args: "cx=<mm> cy=<mm> r=<mm> [layer=<NAME>]",
        summary: "Draft CIRCLE entity",
    },
    CommandSpec {
        verb: "draw.arc",
        args: "cx=<mm> cy=<mm> r=<mm> start=<deg> end=<deg>",
        summary: "Draft ARC entity",
    },
    CommandSpec {
        verb: "draw.rect",
        args: "x=<mm> y=<mm> w=<mm> h=<mm> [layer=<NAME>]",
        summary: "Draft RECT entity",
    },
    CommandSpec {
        verb: "draw.polyline",
        args: "pts=<x,y;...> [closed=true|false]",
        summary: "Draft LWPOLYLINE entity",
    },
    CommandSpec {
        verb: "draw.dim",
        args: "x1=<mm> y1=<mm> x2=<mm> y2=<mm> [offset=<mm>]",
        summary: "Draft DIMENSION entity",
    },
    CommandSpec {
        verb: "draw.text",
        args: "x=<mm> y=<mm> [h=<mm>] text=<TEXT>",
        summary: "Draft TEXT annotation",
    },
    CommandSpec {
        verb: "draw.quick",
        args: "",
        summary: "Insert quick entity for active tool",
    },
    CommandSpec {
        verb: "entity.select",
        args: "<id|none>",
        summary: "Select CAD entity by ID",
    },
    CommandSpec {
        verb: "entity.move",
        args: "dx=<mm> dy=<mm>",
        summary: "Move selected entity in mm",
    },
    CommandSpec {
        verb: "entity.delete",
        args: "",
        summary: "Delete selected CAD entity",
    },
    CommandSpec {
        verb: "text.set",
        args: "<TEXT>",
        summary: "Set text or dimension label",
    },
    CommandSpec {
        verb: "measure.add",
        args: "x=<mm> y=<mm>",
        summary: "Add Measure point in mm",
    },
    CommandSpec {
        verb: "measure.clear",
        args: "",
        summary: "Clear Measure points",
    },
    CommandSpec {
        verb: "draft.finish",
        args: "[open|close]",
        summary: "Finish or close active polyline",
    },
    CommandSpec {
        verb: "layer.select",
        args: "<idx|name>",
        summary: "Select active CAD layer",
    },
    CommandSpec {
        verb: "layer.add",
        args: "[name=<NAME>]",
        summary: "Add CAD layer (max 8)",
    },
    CommandSpec {
        verb: "layer.vis",
        args: "<idx|name> [on|off|toggle]",
        summary: "Toggle CAD layer visibility",
    },
    CommandSpec {
        verb: "layer.lock",
        args: "<idx|name> [on|off|toggle]",
        summary: "Toggle CAD layer lock",
    },
    CommandSpec {
        verb: "osnap",
        args: "<on|off|toggle|end|mid|cen>",
        summary: "Toggle OSNAP or snap modes",
    },
    CommandSpec {
        verb: "ortho",
        args: "<on|off|toggle>",
        summary: "Toggle 90-deg ORTHO lock",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle|step +N|-N|=N>",
        summary: "Configure grid visibility or step",
    },
    CommandSpec {
        verb: "zoom",
        args: "<+N|-N|=N|in|out|fit>",
        summary: "Adjust or fit camera zoom",
    },
    CommandSpec {
        verb: "pan",
        args: "dx=<mm> dy=<mm>",
        summary: "Pan viewport camera in mm",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last CAD edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone CAD edit",
    },
    CommandSpec {
        verb: "tab",
        args: "<layers|files>",
        summary: "Switch inspector tab",
    },
    CommandSpec {
        verb: "doc.new",
        args: "",
        summary: "Start blank millimeter sheet",
    },
    CommandSpec {
        verb: "doc.showcase",
        args: "",
        summary: "Load Bracket & Bay showcase",
    },
    CommandSpec {
        verb: "file.path",
        args: "<PATH>",
        summary: "Set target DXF path",
    },
    CommandSpec {
        verb: "dxf.save",
        args: "[path=<PATH>]",
        summary: "Save AutoCAD DXF R2000",
    },
    CommandSpec {
        verb: "dxf.load",
        args: "[path=<PATH>]",
        summary: "Load AutoCAD DXF R12/R2000",
    },
    CommandSpec {
        verb: "export.svg",
        args: "",
        summary: "Export precision SVG 1.1",
    },
    CommandSpec {
        verb: "export.pdf",
        args: "",
        summary: "Export scale PDF 1.4",
    },
    CommandSpec {
        verb: "files.refresh",
        args: "",
        summary: "Refresh /home/*.dxf list",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh CAD drawing status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for CADStudio Pro.
pub fn schema_json(doc: &CadDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("cadstudio", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete bounded (`<= 120` nodes) OS-Native Semantic UI v3 tree for CADStudio Pro.
pub fn build_semantic_tree(doc: &CadDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | {} layers | {} ents | {} | {}%",
        doc.title,
        doc.layers.len(),
        doc.entities.len(),
        doc.tool.name(),
        doc.camera.zoom_percent()
    );
    tree.app_control(layout::app_control_rect(), "CADStudio Pro Control", &ctl_summary);

    // 1. Top Toolbar (14 interactive controls + 1 coordinate HUD readout)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Blank CAD Sheet", true, false);
    tree.button(NID_LOAD_DXF, layout::load_dxf_rect(), "Load DXF File", true, false);
    tree.button(NID_SAVE_DXF, layout::save_dxf_rect(), "Save DXF File", true, false);
    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export SVG 1.1", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export Scale PDF", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DEL, layout::del_rect(), "Delete Selected Entity", has_sel, false);

    tree.button(NID_ZOOM_OUT, layout::zoom_out_rect(), "Zoom Out", true, false);
    tree.button(NID_ZOOM_IN, layout::zoom_in_rect(), "Zoom In", true, false);
    tree.button(NID_ZOOM_FIT, layout::zoom_fit_rect(), "Zoom Fit Drawing", true, false);

    tree.checkbox(NID_OSNAP, layout::osnap_rect(), "OSNAP Toggle", doc.osnap.enabled, true);
    tree.checkbox(NID_ORTHO, layout::ortho_rect(), "ORTHO 90-Deg Lock (F8)", doc.ortho, true);
    tree.checkbox(NID_GRID, layout::grid_rect(), "Blueprint Grid Toggle", doc.show_grid, true);

    let coord_val = format!(
        "X:{:.1} Y:{:.1} mm | {}%",
        doc.cursor_world.x,
        doc.cursor_world.y,
        doc.camera.zoom_percent()
    );
    tree.label_val(NID_COORD_HUD, layout::coord_hud_rect(), "World Coordinates", &coord_val);

    // 2. Left Tool Rail (9 tools + 3 OSNAP + Grid Step slider & +/- + Finish + Showcase)
    for (i, tool) in CadTool::ALL.iter().copied().enumerate() {
        let lbl = format!("CAD Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + (i as u32), layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.checkbox(NID_OSNAP_END, layout::osnap_end_rect(), "OSNAP Endpoint", doc.osnap.endpoint, true);
    tree.checkbox(NID_OSNAP_MID, layout::osnap_mid_rect(), "OSNAP Midpoint", doc.osnap.midpoint, true);
    tree.checkbox(NID_OSNAP_CEN, layout::osnap_cen_rect(), "OSNAP Center", doc.osnap.center, true);

    tree.slider(
        NID_GRID_STEP,
        layout::grid_step_slider_rect(),
        "Grid Step (mm)",
        &format!("{:.0}mm", doc.osnap.grid_step_mm),
        true,
        false,
    );
    tree.button(
        NID_GRID_DOWN,
        layout::grid_step_down_rect(),
        "Decrease Grid Step",
        doc.grid_step_idx > 0,
        false,
    );
    tree.button(
        NID_GRID_UP,
        layout::grid_step_up_rect(),
        "Increase Grid Step",
        doc.grid_step_idx + 1 < GRID_STEPS_MM.len(),
        false,
    );
    let fin_lbl = if !doc.draft_pts.is_empty() {
        format!("Close/Finish Draft ({} pts)", doc.draft_pts.len())
    } else {
        String::from("Close Polyline / Finish")
    };
    tree.button(NID_FINISH_DRAFT, layout::finish_draft_rect(), &fin_lbl, true, !doc.draft_pts.is_empty());
    tree.button(NID_LOAD_SHOWCASE, layout::load_showcase_rect(), "Load Bracket & Floor Plan Showcase", true, false);

    // 3. Right CAD Inspector Tabs + Active Panel
    tree.tab(
        NID_TAB_LAYERS,
        layout::tab_layers_rect(),
        "Layers & CAD",
        doc.inspector_tab == InspectorTab::LayersCad,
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
        InspectorTab::LayersCad => {
            tree.button(NID_ADD_LAYER, layout::add_layer_rect(), "Add CAD Layer", doc.layers.len() < 8, false);

            let max_l_scroll = doc.layers.len().saturating_sub(MAX_VISIBLE_LAYERS);
            let l_scroll = doc.layer_scroll.min(max_l_scroll);
            let vis_layers = doc.layers.len().saturating_sub(l_scroll).min(MAX_VISIBLE_LAYERS);
            let layers_summary = format!("{} layers (active: {})", doc.layers.len(), doc.active_layer_name());
            tree.scrollarea(NID_LAYERS_LIST, layout::layers_list_rect(), "CAD Layers List", &layers_summary);

            for row in 0..vis_layers {
                let idx = l_scroll + row;
                let l = &doc.layers[idx];
                let vis_lbl = format!("Layer Visibility: {}", l.name);
                let mut vis_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
                if l.visible {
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

                let lock_lbl = format!("Layer Lock: {}", l.name);
                let mut lock_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE;
                if l.locked {
                    lock_st |= ST_CHECKED;
                }
                tree.push_child(
                    NID_LAYER_LOCK_BASE + (row as u32),
                    NID_LAYERS_LIST,
                    Role::Checkbox,
                    lock_st,
                    layout::layer_lock_rect(row),
                    &lock_lbl,
                    "",
                );

                let cnt = doc.layer_entity_count(&l.name);
                let val = format!(
                    "{} ents | ACI {}{}",
                    cnt,
                    l.aci_color,
                    if l.locked { " [LOCK]" } else { "" }
                );
                tree.list_item_in(
                    NID_LAYER_ROW_BASE + (row as u32),
                    NID_LAYERS_LIST,
                    layout::layer_row_rect(row),
                    &l.name,
                    &val,
                    doc.active_layer == idx,
                );
            }

            let (s1, s2) = doc.selected_summary();
            let info_val = format!("{s1} | {s2}");
            tree.label_val(NID_SELECTED_INFO, layout::selected_info_rect(), "Inspector Readout", &info_val);

            let clear_lbl = if doc.tool == CadTool::Measure {
                "Clear Measure"
            } else {
                "Close Polyline"
            };
            tree.button(NID_CLEAR_MEAS_OR_CLOSE, layout::clear_measure_rect(), clear_lbl, true, false);
            let add_lbl = format!("Add {} Entity", doc.tool.name());
            tree.button(NID_ADD_QUICK_ENTITY, layout::add_quick_entity_rect(), &add_lbl, true, false);

            tree.textbox(
                NID_TEXT_INPUT,
                layout::text_input_rect(),
                "Text / Dimension Label",
                &doc.text_input,
                doc.focus == FocusField::TextLabel,
            );
            tree.textbox(
                NID_FILENAME,
                layout::filename_quick_rect(),
                "DXF File Path",
                &doc.file_path,
                doc.focus == FocusField::Filename,
            );

            tree.button(NID_INSP_SAVE_DXF, layout::inspector_save_dxf_rect(), "Quick Save DXF", true, false);
            tree.button(NID_INSP_EXPORT_SVG, layout::inspector_export_svg_rect(), "Quick Export SVG", true, false);
            tree.button(NID_INSP_EXPORT_PDF, layout::inspector_export_pdf_rect(), "Quick Export PDF", true, false);
        }
        InspectorTab::Files => {
            tree.textbox(
                NID_FILENAME,
                layout::files_path_input_rect(),
                "DXF File Path",
                &doc.file_path,
                doc.focus == FocusField::Filename,
            );
            tree.button(NID_FILES_SAVE_DXF, layout::files_save_dxf_rect(), "Save DXF to /home", true, false);
            tree.button(NID_FILES_LOAD_DXF, layout::files_load_dxf_rect(), "Load DXF from /home", true, false);
            tree.button(NID_FILES_REFRESH, layout::files_refresh_rect(), "Refresh /home DXF List", true, false);
            tree.button(NID_FILES_SVG, layout::files_export_svg_rect(), "Export Precision SVG", true, false);
            tree.button(NID_FILES_PDF, layout::files_export_pdf_rect(), "Export Scale PDF", true, false);

            let max_f_scroll = doc.home_files.len().saturating_sub(MAX_VISIBLE_FILES);
            let f_scroll = doc.file_scroll.min(max_f_scroll);
            let vis_files = doc.home_files.len().saturating_sub(f_scroll).min(MAX_VISIBLE_FILES);
            let files_val = format!("{} DXF files", doc.home_files.len());
            tree.scrollarea(NID_FILES_LIST, layout::files_list_rect(), "DXF Files List", &files_val);

            for row in 0..vis_files {
                let idx = f_scroll + row;
                let path = &doc.home_files[idx];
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

    // 4. Center Blueprint Canvas (Role::Canvas, CAP_COMMAND | CAP_SCROLL | CAP_ADJUST | CAP_INVOKE) & Status Bar
    let vp_val = format!(
        "{} layers | {} entities | Tool:{} | Layer:{} | OSNAP:{} | ORTHO:{} | Zoom:{}%",
        doc.layers.len(),
        doc.entities.len(),
        doc.tool.name(),
        doc.active_layer_name(),
        if doc.osnap.enabled { "ON" } else { "OFF" },
        if doc.ortho { "ON" } else { "OFF" },
        doc.camera.zoom_percent()
    );
    let mut vp_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        vp_st |= ST_FOCUSED;
    }
    tree.push(
        NID_VIEWPORT,
        Role::Canvas,
        vp_st,
        VIEWPORT_RECT,
        "CAD Blueprint Canvas (mm)",
        &vp_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_f64_arg(args: &str, key: &str) -> Option<f64> {
    parse_kv_arg(args, key)?.trim().parse::<f64>().ok()
}

fn parse_bool_toggle(raw: &str) -> Option<Option<bool>> {
    let s = raw.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(None)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(Some(true))
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(Some(false))
    } else {
        None
    }
}

fn parse_tool_name(raw: &str) -> Option<CadTool> {
    let s = raw.trim();
    if verb_eq(s, "select") || verb_eq(s, "sel") {
        Some(CadTool::Select)
    } else if verb_eq(s, "line") {
        Some(CadTool::Line)
    } else if verb_eq(s, "polyline") || verb_eq(s, "pline") || verb_eq(s, "lwpolyline") {
        Some(CadTool::Polyline)
    } else if verb_eq(s, "circle") || verb_eq(s, "circ") {
        Some(CadTool::Circle)
    } else if verb_eq(s, "arc") {
        Some(CadTool::Arc)
    } else if verb_eq(s, "rect") || verb_eq(s, "rectangle") {
        Some(CadTool::Rect)
    } else if verb_eq(s, "dim") || verb_eq(s, "dimension") {
        Some(CadTool::Dimension)
    } else if verb_eq(s, "text") {
        Some(CadTool::Text)
    } else if verb_eq(s, "measure") || verb_eq(s, "meas") {
        Some(CadTool::Measure)
    } else {
        None
    }
}

fn handle_zoom_arg(doc: &mut CadDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "fit") || verb_eq(s, "reset") {
        doc.zoom_fit(VIEWPORT_RECT.width(), VIEWPORT_RECT.height());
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
    let Some(next) = parse_adjust_delta(clean, doc.camera.zoom_percent(), 25, 15, 2200) else {
        return SemanticOutcome::Unsupported;
    };
    doc.set_zoom_percent(next);
    SemanticOutcome::Ok
}

fn handle_grid_step_adjust(doc: &mut CadDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let clean = s
        .strip_suffix("mm")
        .or_else(|| s.strip_suffix("MM"))
        .unwrap_or(s)
        .trim();
    if verb_eq(clean, "inc") {
        doc.step_grid_size(1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(clean, "dec") {
        doc.step_grid_size(-1);
        return SemanticOutcome::Ok;
    }
    if verb_eq(clean, "min") {
        doc.grid_step_idx = 0;
        doc.osnap.grid_step_mm = GRID_STEPS_MM[0];
        doc.status = format!("Grid step: {:.0} mm", doc.osnap.grid_step_mm);
        return SemanticOutcome::Ok;
    }
    if verb_eq(clean, "max") {
        doc.grid_step_idx = GRID_STEPS_MM.len() - 1;
        doc.osnap.grid_step_mm = GRID_STEPS_MM[doc.grid_step_idx];
        doc.status = format!("Grid step: {:.0} mm", doc.osnap.grid_step_mm);
        return SemanticOutcome::Ok;
    }
    // Check if an exact grid step in mm was requested (e.g., "=5" or "25")
    let exact_str = clean.strip_prefix('=').unwrap_or(clean);
    if !clean.starts_with('+') && !clean.starts_with('-') {
        if let Ok(mm) = exact_str.trim().parse::<f64>() {
            if let Some(idx) = GRID_STEPS_MM.iter().position(|&v| libm::fabs(v - mm) < 0.01) {
                doc.grid_step_idx = idx;
                doc.osnap.grid_step_mm = GRID_STEPS_MM[idx];
                doc.status = format!("Grid step: {:.0} mm", doc.osnap.grid_step_mm);
                return SemanticOutcome::Ok;
            }
        }
    }
    let max_idx = (GRID_STEPS_MM.len() - 1) as i32;
    if let Some(next_idx) = parse_adjust_delta(clean, doc.grid_step_idx as i32, 1, 0, max_idx) {
        doc.grid_step_idx = next_idx as usize;
        doc.osnap.grid_step_mm = GRID_STEPS_MM[doc.grid_step_idx];
        doc.status = format!("Grid step: {:.0} mm", doc.osnap.grid_step_mm);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn handle_layers_scroll(doc: &mut CadDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.layers.len().saturating_sub(MAX_VISIBLE_LAYERS);
    if verb_eq(s, "up") {
        doc.scroll_layers(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_layers(1);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.layer_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.layer_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, doc.layer_scroll as i32, 1, 0, max_scroll as i32) {
        doc.layer_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Layers scroll {}/{}", doc.layer_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_files_scroll(doc: &mut CadDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.home_files.len().saturating_sub(MAX_VISIBLE_FILES);
    if verb_eq(s, "up") {
        doc.scroll_files(-1);
    } else if verb_eq(s, "down") {
        doc.scroll_files(1);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        doc.file_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        doc.file_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, doc.file_scroll as i32, 1, 0, max_scroll as i32) {
        doc.file_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!("Files scroll {}/{}", doc.file_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_viewport_scroll(doc: &mut CadDoc, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let step = (20.0 / doc.camera.px_per_mm.max(0.5)).max(5.0);
    if verb_eq(s, "up") {
        doc.pan_mm(0.0, step);
    } else if verb_eq(s, "down") {
        doc.pan_mm(0.0, -step);
    } else if verb_eq(s, "left") {
        doc.pan_mm(-step, 0.0);
    } else if verb_eq(s, "right") {
        doc.pan_mm(step, 0.0);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.pan_mm(0.0, step * 3.0);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.pan_mm(0.0, -step * 3.0);
    } else if verb_eq(s, "fit") || verb_eq(s, "reset") || verb_eq(s, "home") {
        doc.zoom_fit(VIEWPORT_RECT.width(), VIEWPORT_RECT.height());
        return SemanticOutcome::Ok;
    } else if verb_eq(s, "zoom_in") || verb_eq(s, "in") {
        doc.zoom_in();
        return SemanticOutcome::Ok;
    } else if verb_eq(s, "zoom_out") || verb_eq(s, "out") {
        doc.zoom_out();
        return SemanticOutcome::Ok;
    } else if parse_kv_arg(s, "dx").is_some() || parse_kv_arg(s, "dy").is_some() {
        let dx = parse_f64_arg(s, "dx").unwrap_or(0.0);
        let dy = parse_f64_arg(s, "dy").unwrap_or(0.0);
        doc.pan_mm(dx, dy);
    } else {
        return SemanticOutcome::Unsupported;
    }
    doc.status = format!(
        "Camera ({:.1}, {:.1} mm) {}%",
        doc.camera.center_x,
        doc.camera.center_y,
        doc.camera.zoom_percent()
    );
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against `CadDoc` and `FsBackend`.
pub fn execute_command(
    doc: &mut CadDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let ts = now_ms();

    if verb_eq(verb, "tool") {
        let Some(t) = parse_tool_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        if doc.tool == CadTool::Polyline && doc.draft_pts.len() >= 2 {
            doc.finish_polyline(false);
        } else {
            doc.draft_pts.clear();
        }
        doc.tool = t;
        doc.focus = FocusField::None;
        doc.status = format!("CAD Tool: {}", t.name());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tool", t.name(), args.trim());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draw.line") {
        let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
            parse_f64_arg(args, "x1"),
            parse_f64_arg(args, "y1"),
            parse_f64_arg(args, "x2"),
            parse_f64_arg(args, "y2"),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        let layer = parse_kv_arg(args, "layer");
        match doc.add_entity_checked(
            layer,
            EntityKind::Line {
                p1: Pt::new(x1, y1),
                p2: Pt::new(x2, y2),
            },
        ) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.line", &format!("#{id}"), args);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.circle") {
        let (Some(cx), Some(cy), Some(r)) = (
            parse_f64_arg(args, "cx"),
            parse_f64_arg(args, "cy"),
            parse_f64_arg(args, "r"),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        if r <= 0.0 {
            return SemanticOutcome::Unsupported;
        }
        let layer = parse_kv_arg(args, "layer");
        match doc.add_entity_checked(
            layer,
            EntityKind::Circle {
                center: Pt::new(cx, cy),
                radius: r,
            },
        ) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.circle", &format!("#{id}"), args);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.arc") {
        let (Some(cx), Some(cy), Some(r), Some(start_deg), Some(end_deg)) = (
            parse_f64_arg(args, "cx"),
            parse_f64_arg(args, "cy"),
            parse_f64_arg(args, "r"),
            parse_f64_arg(args, "start"),
            parse_f64_arg(args, "end"),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        if r <= 0.0 {
            return SemanticOutcome::Unsupported;
        }
        let layer = parse_kv_arg(args, "layer");
        match doc.add_entity_checked(
            layer,
            EntityKind::Arc {
                center: Pt::new(cx, cy),
                radius: r,
                start_deg,
                end_deg,
            },
        ) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.arc", &format!("#{id}"), args);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.rect") {
        let (Some(x), Some(y), Some(w), Some(h)) = (
            parse_f64_arg(args, "x"),
            parse_f64_arg(args, "y"),
            parse_f64_arg(args, "w"),
            parse_f64_arg(args, "h"),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        if w <= 0.0 || h <= 0.0 {
            return SemanticOutcome::Unsupported;
        }
        let layer = parse_kv_arg(args, "layer");
        match doc.add_entity_checked(layer, EntityKind::Rect { x, y, w, h }) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.rect", &format!("#{id}"), args);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.polyline") {
        let Some(pts_str) = parse_kv_arg(args, "pts") else {
            return SemanticOutcome::Unsupported;
        };
        let mut points = Vec::new();
        for pair in pts_str.split(';') {
            let p = pair.trim();
            if p.is_empty() {
                continue;
            }
            let Some((xs, ys)) = p.split_once(',') else {
                return SemanticOutcome::Unsupported;
            };
            let (Ok(x), Ok(y)) = (xs.trim().parse::<f64>(), ys.trim().parse::<f64>()) else {
                return SemanticOutcome::Unsupported;
            };
            points.push(Pt::new(x, y));
        }
        if points.len() < 2 {
            return SemanticOutcome::Unsupported;
        }
        let closed = parse_kv_arg(args, "closed")
            .map(|v| verb_eq(v, "true") || v == "1" || verb_eq(v, "yes"))
            .unwrap_or(false);
        let layer = parse_kv_arg(args, "layer");
        match doc.add_entity_checked(layer, EntityKind::LwPolyline { points, closed }) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.polyline", &format!("#{id}"), pts_str);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.dim") {
        let (Some(x1), Some(y1), Some(x2), Some(y2)) = (
            parse_f64_arg(args, "x1"),
            parse_f64_arg(args, "y1"),
            parse_f64_arg(args, "x2"),
            parse_f64_arg(args, "y2"),
        ) else {
            return SemanticOutcome::Unsupported;
        };
        let offset = parse_f64_arg(args, "offset").unwrap_or(14.0);
        let label_override = parse_kv_arg(args, "label").map(String::from);
        let layer = parse_kv_arg(args, "layer").or_else(|| {
            doc.layers
                .iter()
                .any(|l| l.name == "DIMENSIONS" && !l.locked)
                .then_some("DIMENSIONS")
        });
        match doc.add_entity_checked(
            layer,
            EntityKind::Dimension {
                p1: Pt::new(x1, y1),
                p2: Pt::new(x2, y2),
                offset,
                label_override,
            },
        ) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.dim", &format!("#{id}"), args);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.text") {
        let (Some(x), Some(y)) = (parse_f64_arg(args, "x"), parse_f64_arg(args, "y")) else {
            return SemanticOutcome::Unsupported;
        };
        let height = parse_f64_arg(args, "h").unwrap_or(4.0).clamp(1.0, 40.0);
        let content = parse_kv_arg(args, "text")
            .map(String::from)
            .unwrap_or_else(|| doc.text_input.clone());
        let layer = parse_kv_arg(args, "layer").or_else(|| {
            doc.layers
                .iter()
                .any(|l| l.name == "ANNOTATIONS" && !l.locked)
                .then_some("ANNOTATIONS")
        });
        match doc.add_entity_checked(
            layer,
            EntityKind::Text {
                pos: Pt::new(x, y),
                height,
                rotation_deg: 0.0,
                content: content.clone(),
            },
        ) {
            Ok(id) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.text", &format!("#{id}"), &content);
                return SemanticOutcome::Ok;
            }
            Err(_) => return SemanticOutcome::Unsupported,
        }
    }

    if verb_eq(verb, "draw.quick") {
        if doc.add_quick_entity_for_tool() {
            let status = doc.status.clone();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draw.quick", doc.tool.name(), &status);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "entity.select") {
        let a = args.trim();
        if verb_eq(a, "none") {
            doc.selected = None;
            doc.status = String::from("Deselected entity");
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "entity.select", "none", "cleared");
            return SemanticOutcome::Ok;
        }
        let Ok(id) = a.parse::<u32>() else {
            return SemanticOutcome::Unsupported;
        };
        if doc.select_entity_by_id(id) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "entity.select", &format!("#{id}"), "selected");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "entity.move") {
        let dx_opt = parse_f64_arg(args, "dx");
        let dy_opt = parse_f64_arg(args, "dy");
        if dx_opt.is_none() && dy_opt.is_none() {
            return SemanticOutcome::Unsupported;
        }
        let dx = dx_opt.unwrap_or(0.0);
        let dy = dy_opt.unwrap_or(0.0);
        if doc.nudge_selected(dx, dy) {
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "entity.move", "selected", args);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "entity.delete") {
        if doc.delete_selected() {
            let st = doc.status.clone();
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "entity.delete", "selected", &st);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "text.set") {
        let val = unquote(args);
        doc.set_text_input(val);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "text.set", "text_input", val);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "measure.add") {
        let (Some(x), Some(y)) = (parse_f64_arg(args, "x"), parse_f64_arg(args, "y")) else {
            return SemanticOutcome::Unsupported;
        };
        doc.tool = CadTool::Measure;
        doc.measure.points.push(Pt::new(x, y));
        doc.measure.recompute();
        doc.status = format!(
            "Measure ({} pts): L={:.2} mm Area={:.2} mm2",
            doc.measure.points.len(),
            doc.measure.total_length_mm,
            doc.measure.closed_area_mm2
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "measure.add", "measure", args);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "measure.clear") {
        doc.measure.clear();
        doc.status = String::from("Cleared measure points");
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "measure.clear", "measure", "cleared");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draft.finish") {
        let a = args.trim();
        let closed = if a.is_empty() || verb_eq(a, "close") || verb_eq(a, "closed") {
            true
        } else if verb_eq(a, "open") {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if doc.draft_pts.len() >= 2 {
            doc.finish_polyline(closed);
        } else {
            doc.draft_pts.clear();
            doc.status = String::from("Cleared draft points");
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "draft.finish", "polyline", if closed { "closed" } else { "open" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.select") {
        let Some(idx) = doc.resolve_layer_index(unquote(args)) else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_layer(idx);
        let lname = doc.layers[idx].name.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "layer.select", &lname, &format!("idx={idx}"));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.add") {
        let name = parse_kv_arg(args, "name").or_else(|| {
            let t = unquote(args);
            (!t.is_empty()).then_some(t)
        });
        if doc.add_layer_named(name) {
            let lname = String::from(doc.active_layer_name());
            doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "layer.add", &lname, "added");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "layer.vis") {
        let (target, mode) = parse_command_line(args);
        let Some(idx) = doc.resolve_layer_index(unquote(target)) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(opt_bool) = parse_bool_toggle(mode) else {
            return SemanticOutcome::Unsupported;
        };
        match opt_bool {
            None => doc.toggle_layer_visible(idx),
            Some(v) => {
                doc.push_undo();
                doc.layers[idx].visible = v;
                doc.dirty = true;
                doc.status = format!(
                    "Layer '{}' {}",
                    doc.layers[idx].name,
                    if v { "SHOWN" } else { "HIDDEN" }
                );
            }
        }
        let lname = doc.layers[idx].name.clone();
        let vis = doc.layers[idx].visible;
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "layer.vis", &lname, if vis { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layer.lock") {
        let (target, mode) = parse_command_line(args);
        let Some(idx) = doc.resolve_layer_index(unquote(target)) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(opt_bool) = parse_bool_toggle(mode) else {
            return SemanticOutcome::Unsupported;
        };
        match opt_bool {
            None => doc.toggle_layer_locked(idx),
            Some(v) => {
                doc.push_undo();
                doc.layers[idx].locked = v;
                doc.dirty = true;
                doc.status = format!(
                    "Layer '{}' {}",
                    doc.layers[idx].name,
                    if v { "LOCKED" } else { "UNLOCKED" }
                );
            }
        }
        let lname = doc.layers[idx].name.clone();
        let locked = doc.layers[idx].locked;
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "layer.lock", &lname, if locked { "locked" } else { "unlocked" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "osnap") {
        let (tok, rest) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "toggle") {
            doc.osnap.enabled = !doc.osnap.enabled;
        } else if verb_eq(tok, "on") || tok == "1" || verb_eq(tok, "true") {
            doc.osnap.enabled = true;
        } else if verb_eq(tok, "off") || tok == "0" || verb_eq(tok, "false") {
            doc.osnap.enabled = false;
        } else if verb_eq(tok, "end") || verb_eq(tok, "endpoint") {
            let Some(ov) = parse_bool_toggle(rest) else {
                return SemanticOutcome::Unsupported;
            };
            doc.osnap.endpoint = ov.unwrap_or(!doc.osnap.endpoint);
        } else if verb_eq(tok, "mid") || verb_eq(tok, "midpoint") {
            let Some(ov) = parse_bool_toggle(rest) else {
                return SemanticOutcome::Unsupported;
            };
            doc.osnap.midpoint = ov.unwrap_or(!doc.osnap.midpoint);
        } else if verb_eq(tok, "cen") || verb_eq(tok, "center") {
            let Some(ov) = parse_bool_toggle(rest) else {
                return SemanticOutcome::Unsupported;
            };
            doc.osnap.center = ov.unwrap_or(!doc.osnap.center);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.status = format!(
            "OSNAP {} (E:{} M:{} C:{})",
            if doc.osnap.enabled { "ON" } else { "OFF" },
            if doc.osnap.endpoint { "1" } else { "0" },
            if doc.osnap.midpoint { "1" } else { "0" },
            if doc.osnap.center { "1" } else { "0" }
        );
        let st = doc.status.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "osnap", "osnap", &st);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ortho") {
        let Some(ov) = parse_bool_toggle(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.ortho = ov.unwrap_or(!doc.ortho);
        doc.status = String::from(if doc.ortho { "ORTHO 90-deg ON" } else { "ORTHO OFF" });
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "ortho", "ortho", if doc.ortho { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let (tok, rest) = parse_command_line(args);
        if verb_eq(tok, "step") {
            let out = handle_grid_step_adjust(doc, rest);
            if out == SemanticOutcome::Ok {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "grid", "step", &format!("{:.0}mm", doc.osnap.grid_step_mm));
            }
            return out;
        }
        let Some(ov) = parse_bool_toggle(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_grid = ov.unwrap_or(!doc.show_grid);
        doc.status = String::from(if doc.show_grid { "Blueprint Grid ON" } else { "Blueprint Grid OFF" });
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "grid", "visible", if doc.show_grid { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "zoom") {
        let out = handle_zoom_arg(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(
                ts,
                LogActor::Agent,
                0,
                "zoom",
                "camera",
                &format!("{}%", doc.camera.zoom_percent()),
            );
        }
        return out;
    }

    if verb_eq(verb, "pan") {
        let dx_opt = parse_f64_arg(args, "dx");
        let dy_opt = parse_f64_arg(args, "dy");
        if dx_opt.is_none() && dy_opt.is_none() {
            return SemanticOutcome::Unsupported;
        }
        doc.pan_mm(dx_opt.unwrap_or(0.0), dy_opt.unwrap_or(0.0));
        doc.status = format!("Panned camera to ({:.1}, {:.1} mm)", doc.camera.center_x, doc.camera.center_y);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "pan", "camera", args);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        let st = doc.status.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", "history", &st);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        let st = doc.status.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "redo", "history", &st);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        if verb_eq(a, "layers") || verb_eq(a, "cad") {
            doc.inspector_tab = InspectorTab::LayersCad;
        } else if verb_eq(a, "files") {
            doc.inspector_tab = InspectorTab::Files;
            doc.refresh_home_files(fs);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "tab", "inspector", a);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.new") {
        doc.new_blank_drawing();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "doc.new", "sheet", "blank");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "doc.showcase") {
        doc.load_showcase_drawing();
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "doc.showcase",
            "sheet",
            &format!("{} ents", doc.entities.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "file.path") {
        let p = unquote(args);
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("DXF path set: {}", doc.file_path);
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "file.path", p, "set");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dxf.save") {
        let override_path = parse_kv_arg(args, "path").or_else(|| {
            let t = unquote(args);
            (!t.is_empty()).then_some(t)
        });
        if let Some(p) = override_path {
            doc.file_path = String::from(p);
        }
        match doc.save_dxf_to_fs(fs) {
            Ok(saved) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "dxf.save", &saved, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Save DXF failed: {e}");
                return SemanticOutcome::Unsupported;
            }
        }
    }

    if verb_eq(verb, "dxf.load") {
        let path = parse_kv_arg(args, "path")
            .map(String::from)
            .or_else(|| {
                let t = unquote(args);
                (!t.is_empty()).then(|| String::from(t))
            })
            .unwrap_or_else(|| doc.normalized_dxf_path());
        match doc.load_dxf_from_fs(fs, &path) {
            Ok(()) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "dxf.load", &path, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Load DXF failed: {e}");
                return SemanticOutcome::Unsupported;
            }
        }
    }

    if verb_eq(verb, "export.svg") {
        match doc.export_svg_to_fs(fs) {
            Ok(path) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.svg", &path, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Export SVG failed: {e}");
                return SemanticOutcome::Unsupported;
            }
        }
    }

    if verb_eq(verb, "export.pdf") {
        match doc.export_pdf_to_fs(fs) {
            Ok(path) => {
                doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "export.pdf", &path, "ok");
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Export PDF failed: {e}");
                return SemanticOutcome::Unsupported;
            }
        }
    }

    if verb_eq(verb, "files.refresh") {
        doc.refresh_home_files(fs);
        doc.status = format!("Refreshed /home ({} DXF files)", doc.home_files.len());
        doc.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "files.refresh",
            "/home",
            &format!("{} files", doc.home_files.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: tool draw.* entity.* text.set measure.* layer.* osnap ortho grid zoom pan undo/redo dxf.* export.*",
        );
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "commands", &format!("{}", COMMANDS.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "schema", "v3", &format!("{}B", js.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let msg = format!(
            "{} | {} layers | {} ents | Tool:{} | Layer:{} | Zoom:{}%",
            doc.title,
            doc.layers.len(),
            doc.entities.len(),
            doc.tool.name(),
            doc.active_layer_name(),
            doc.camera.zoom_percent()
        );
        doc.status = msg.clone();
        doc.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", &doc.title.clone(), &msg);
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `CadDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut CadDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // Reserved Root Command/Action Controller (NID_APP_CTL = 1)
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
            doc.new_blank_drawing();
            SemanticOutcome::Ok
        }
        NID_LOAD_DXF | NID_FILES_LOAD_DXF if is_click => {
            let path = doc.normalized_dxf_path();
            if let Err(e) = doc.load_dxf_from_fs(fs, &path) {
                doc.status = format!("Load DXF failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_DXF | NID_INSP_SAVE_DXF | NID_FILES_SAVE_DXF if is_click => {
            if let Err(e) = doc.save_dxf_to_fs(fs) {
                doc.status = format!("Save DXF failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SVG | NID_INSP_EXPORT_SVG | NID_FILES_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("Export SVG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF | NID_INSP_EXPORT_PDF | NID_FILES_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("Export PDF failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_FILES_REFRESH if is_click => {
            doc.refresh_home_files(fs);
            doc.status = format!("Refreshed /home ({} DXF files)", doc.home_files.len());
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
        NID_DEL if is_click => {
            doc.delete_selected();
            SemanticOutcome::Ok
        }
        NID_ZOOM_OUT if is_click => {
            doc.zoom_out();
            SemanticOutcome::Ok
        }
        NID_ZOOM_IN if is_click => {
            doc.zoom_in();
            SemanticOutcome::Ok
        }
        NID_ZOOM_FIT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.zoom_fit(VIEWPORT_RECT.width(), VIEWPORT_RECT.height());
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_zoom_arg(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_OSNAP if is_toggle => {
            doc.osnap.enabled = !doc.osnap.enabled;
            doc.status = String::from(if doc.osnap.enabled { "OSNAP ON" } else { "OSNAP OFF" });
            SemanticOutcome::Ok
        }
        NID_ORTHO if is_toggle => {
            doc.ortho = !doc.ortho;
            doc.status = String::from(if doc.ortho { "ORTHO 90-deg ON" } else { "ORTHO OFF" });
            SemanticOutcome::Ok
        }
        NID_GRID if is_toggle => {
            doc.show_grid = !doc.show_grid;
            doc.status = String::from(if doc.show_grid { "Grid ON" } else { "Grid OFF" });
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + CadTool::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_TOOL_BASE) as usize;
            if doc.tool == CadTool::Polyline && doc.draft_pts.len() >= 2 {
                doc.finish_polyline(false);
            } else {
                doc.draft_pts.clear();
            }
            doc.tool = CadTool::from_index(idx);
            doc.focus = FocusField::None;
            doc.status = format!("CAD Tool: {}", doc.tool.name());
            SemanticOutcome::Ok
        }
        NID_OSNAP_END if is_toggle => {
            doc.osnap.endpoint = !doc.osnap.endpoint;
            doc.status = String::from(if doc.osnap.endpoint { "OSNAP Endpoint ON" } else { "OSNAP Endpoint OFF" });
            SemanticOutcome::Ok
        }
        NID_OSNAP_MID if is_toggle => {
            doc.osnap.midpoint = !doc.osnap.midpoint;
            doc.status = String::from(if doc.osnap.midpoint { "OSNAP Midpoint ON" } else { "OSNAP Midpoint OFF" });
            SemanticOutcome::Ok
        }
        NID_OSNAP_CEN if is_toggle => {
            doc.osnap.center = !doc.osnap.center;
            doc.status = String::from(if doc.osnap.center { "OSNAP Center ON" } else { "OSNAP Center OFF" });
            SemanticOutcome::Ok
        }
        NID_GRID_STEP => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                handle_grid_step_adjust(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_GRID_DOWN if is_click => {
            doc.step_grid_size(-1);
            SemanticOutcome::Ok
        }
        NID_GRID_UP if is_click => {
            doc.step_grid_size(1);
            SemanticOutcome::Ok
        }
        NID_FINISH_DRAFT if is_click => {
            if doc.draft_pts.len() >= 2 {
                doc.finish_polyline(true);
            } else {
                doc.draft_pts.clear();
                doc.measure.clear();
                doc.status = String::from("Cleared draft / measure points");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_SHOWCASE if is_click => {
            doc.load_showcase_drawing();
            SemanticOutcome::Ok
        }
        NID_TAB_LAYERS if is_click => {
            doc.inspector_tab = InspectorTab::LayersCad;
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
        NID_LAYERS_LIST => match action {
            SemanticAction::Scroll(arg) => handle_layers_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_toggle =>
        {
            let row = (id - NID_LAYER_VIS_BASE) as usize;
            let idx = doc.layer_scroll + row;
            if idx < doc.layers.len() {
                doc.toggle_layer_visible(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_LAYER_LOCK_BASE..NID_LAYER_LOCK_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_toggle =>
        {
            let row = (id - NID_LAYER_LOCK_BASE) as usize;
            let idx = doc.layer_scroll + row;
            if idx < doc.layers.len() {
                doc.toggle_layer_locked(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_layers_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
            let row = (id - NID_LAYER_ROW_BASE) as usize;
            let idx = doc.layer_scroll + row;
            if idx < doc.layers.len() {
                doc.select_layer(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CLEAR_MEAS_OR_CLOSE if is_click => {
            if doc.tool == CadTool::Measure {
                doc.measure.clear();
                doc.status = String::from("Cleared measurement");
            } else if doc.draft_pts.len() >= 2 {
                doc.finish_polyline(true);
            } else {
                doc.measure.clear();
                doc.draft_pts.clear();
                doc.status = String::from("Ready");
            }
            SemanticOutcome::Ok
        }
        NID_ADD_QUICK_ENTITY if is_click => {
            doc.add_quick_entity_for_tool();
            SemanticOutcome::Ok
        }
        NID_TEXT_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_text_input(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::TextLabel;
                doc.inspector_tab = InspectorTab::LayersCad;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILENAME => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("DXF path set: {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::Filename;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILES_LIST => match action {
            SemanticAction::Scroll(arg) => handle_files_scroll(doc, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_files_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
            let row = (id - NID_FILE_ROW_BASE) as usize;
            let idx = doc.file_scroll + row;
            if let Some(path) = doc.home_files.get(idx).cloned() {
                if let Err(e) = doc.load_dxf_from_fs(fs, &path) {
                    doc.status = format!("Open DXF failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_VIEWPORT => match action {
            SemanticAction::Command(cmd) => execute_command(doc, fs, cmd),
            SemanticAction::Scroll(arg) => handle_viewport_scroll(doc, arg),
            SemanticAction::Adjust(arg) => handle_zoom_arg(doc, arg),
            SemanticAction::Invoke => {
                doc.add_quick_entity_for_tool();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => {
            if matches!(action, SemanticAction::Focus) {
                // Known interactive nodes that didn't match an arm above
                if matches!(
                    node_id,
                    NID_NEW
                        | NID_LOAD_DXF
                        | NID_SAVE_DXF
                        | NID_EXPORT_SVG
                        | NID_EXPORT_PDF
                        | NID_UNDO
                        | NID_REDO
                        | NID_DEL
                        | NID_ZOOM_OUT
                        | NID_ZOOM_IN
                        | NID_OSNAP
                        | NID_ORTHO
                        | NID_GRID
                        | NID_OSNAP_END
                        | NID_OSNAP_MID
                        | NID_OSNAP_CEN
                        | NID_GRID_DOWN
                        | NID_GRID_UP
                        | NID_FINISH_DRAFT
                        | NID_LOAD_SHOWCASE
                        | NID_TAB_LAYERS
                        | NID_TAB_FILES
                        | NID_ADD_LAYER
                        | NID_CLEAR_MEAS_OR_CLOSE
                        | NID_ADD_QUICK_ENTITY
                        | NID_INSP_SAVE_DXF
                        | NID_INSP_EXPORT_SVG
                        | NID_INSP_EXPORT_PDF
                        | NID_FILES_SAVE_DXF
                        | NID_FILES_LOAD_DXF
                        | NID_FILES_REFRESH
                        | NID_FILES_SVG
                        | NID_FILES_PDF
                ) || (NID_TOOL_BASE..NID_TOOL_BASE + CadTool::ALL.len() as u32).contains(&node_id)
                {
                    return SemanticOutcome::Ok;
                }
            }
            SemanticOutcome::NotFound
        }
    }
}
