//! StencilStudio Pro — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{FocusField, InspectorTab, OpLayer, StencilDoc, Tool, UnitMode};
use crate::layout::{self, MAX_VISIBLE_FILES, MAX_VISIBLE_OBJECTS, STATUS_RECT, VIEWPORT_RECT};

// Stable unique non-zero semantic node IDs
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

pub const NID_TAB_STENCIL: u32 = 60;
pub const NID_TAB_TRACE: u32 = 61;
pub const NID_TAB_EXPORT: u32 = 62;

pub const NID_ISLAND_CARD: u32 = 70;
pub const NID_INSP_CHECK: u32 = 71;
pub const NID_INSP_AUTO_BRIDGE: u32 = 72;
pub const NID_LAYER_VIS_BASE: u32 = 73; // 73..=76
pub const NID_OBJ_SCROLL_UP: u32 = 78;
pub const NID_OBJ_SCROLL_DOWN: u32 = 79;
pub const NID_OBJECT_ROW_BASE: u32 = 80; // 80..=85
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
pub const NID_IMAGE_FILE_ROW_BASE: u32 = 100; // 100..=107

pub const NID_EXPORT_TAB_SVG: u32 = 110;
pub const NID_EXPORT_TAB_DXF: u32 = 111;
pub const NID_EXPORT_TAB_GCODE: u32 = 112;
pub const NID_EXPORT_TAB_PDF: u32 = 113;
pub const NID_EXPORT_TAB_ALL: u32 = 114;
pub const NID_EXPORT_TAB_REFRESH: u32 = 115;
pub const NID_EXPORT_SPEC: u32 = 116;
pub const NID_EXPORT_FILE_ROW_BASE: u32 = 120; // 120..=127

pub const NID_CUTTING_MAT: u32 = 140;
pub const NID_STATUS: u32 = 141;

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

/// Build the complete bounded (`<= 96` nodes, `50+` interactive controls) Semantic UI tree.
pub fn build_semantic_tree(doc: &StencilDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();
    let has_islands = !doc.report.floating_islands.is_empty();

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

    tree.checkbox(NID_MIRROR_VINYL, layout::tb_mirror_rect(), "Mirror Vinyl Horizontal (HTV)", doc.mirrored_htv, true);
    tree.checkbox(NID_REG_MARKS, layout::tb_reg_rect(), "Corner Registration Marks", doc.registration_marks, true);
    tree.checkbox(NID_WEEDING_BOX, layout::tb_weed_rect(), "Weeding Box Border", doc.weeding_box, true);
    tree.checkbox(NID_SNAP_GRID, layout::tb_snap_rect(), "Snap to Grid", doc.snap_grid, true);
    tree.button(
        NID_UNITS_TOGGLE,
        layout::tb_units_rect(),
        if doc.units == UnitMode::Mm { "Units: Millimeters (mm)" } else { "Units: Inches (in)" },
        true,
        doc.units == UnitMode::Inch,
    );
    tree.button(NID_ROT15, layout::tb_rot15_rect(), "Rotate Selected +15 deg", has_sel, false);

    // 2. Left Tool & Operation Layer Rail (22 interactive controls)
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
                tree.checkbox(NID_LAYER_VIS_BASE + (i as u32), layout::layer_vis_rect(i), &lbl, doc.layer_visible[i], true);
            }

            let start = obj_scroll_start(doc);
            let vis = visible_object_count(doc);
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

            for row in 0..vis {
                let rev = doc.items.len() - 1 - (start + row);
                let it = &doc.items[rev];
                let is_island = doc.report.floating_islands.iter().any(|f| f.shape_id == it.id);
                let val = if is_island {
                    format!("{} [ISLAND!]", it.layer.short())
                } else {
                    format!("{} ({})", it.layer.short(), it.type_name())
                };
                tree.list_item(
                    NID_OBJECT_ROW_BASE + (row as u32),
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
            tree.button(NID_TRACE_THR_UP, layout::trace_thr_up_rect(), "Raise Threshold (+16)", doc.trace_threshold < 240, false);
            tree.checkbox(NID_TRACE_INVERT, layout::trace_invert_rect(), "Invert Threshold Mask", doc.trace_invert, true);
            tree.button(NID_TRACE_REFRESH, layout::trace_refresh_rect(), "Refresh /home Images", true, false);
            tree.label_val(NID_TRACE_SUMMARY, layout::trace_summary_rect(), "Trace Status", &doc.last_trace_summary);

            let vis = doc.home_images.len().min(MAX_VISIBLE_FILES);
            for row in 0..vis {
                let path = &doc.home_images[row];
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item(
                    NID_IMAGE_FILE_ROW_BASE + (row as u32),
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
            for row in 0..vis {
                let path = &doc.home_exports[row];
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item(
                    NID_EXPORT_FILE_ROW_BASE + (row as u32),
                    layout::export_file_row_rect(row),
                    fname,
                    path,
                    false,
                );
            }
        }
    }

    // 4. Center Cutting Mat Document & Bottom Status Bar (2 nodes)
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
    tree.document(
        NID_CUTTING_MAT,
        VIEWPORT_RECT,
        "Cutting Mat Workspace",
        &mat_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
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
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_DXF | NID_EXPORT_TAB_DXF if is_click => {
            if let Err(e) = doc.export_dxf_to_fs(fs) {
                doc.status = format!("DXF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GCODE | NID_EXPORT_TAB_GCODE if is_click => {
            if let Err(e) = doc.export_gcode_to_fs(fs) {
                doc.status = format!("G-Code export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF | NID_EXPORT_TAB_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_TAB_ALL if is_click => {
            if let Err(e) = doc.export_all_to_fs(fs) {
                doc.status = format!("Export all failed: {e}");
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
        NID_MIRROR_VINYL if is_toggle => {
            doc.mirror_horizontal();
            SemanticOutcome::Ok
        }
        NID_REG_MARKS if is_toggle => {
            doc.registration_marks = !doc.registration_marks;
            doc.status = String::from(if doc.registration_marks {
                "Corner Registration Marks ON"
            } else {
                "Corner Registration Marks OFF"
            });
            SemanticOutcome::Ok
        }
        NID_WEEDING_BOX if is_toggle => {
            doc.weeding_box = !doc.weeding_box;
            doc.recompute_analysis();
            doc.status = String::from(if doc.weeding_box {
                "Weeding Box Border ON"
            } else {
                "Weeding Box Border OFF"
            });
            SemanticOutcome::Ok
        }
        NID_SNAP_GRID if is_toggle => {
            doc.snap_grid = !doc.snap_grid;
            doc.status = String::from(if doc.snap_grid { "Grid Snap ON" } else { "Grid Snap OFF" });
            SemanticOutcome::Ok
        }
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
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + 4).contains(&id) && is_toggle => {
            let layer = OpLayer::from_index((id - NID_LAYER_VIS_BASE) as usize);
            doc.toggle_layer_visible(layer);
            SemanticOutcome::Ok
        }
        NID_OBJ_SCROLL_UP if is_click => {
            doc.scroll_objects(-3);
            SemanticOutcome::Ok
        }
        NID_OBJ_SCROLL_DOWN if is_click => {
            doc.scroll_objects(3);
            SemanticOutcome::Ok
        }
        id if (NID_OBJECT_ROW_BASE..NID_OBJECT_ROW_BASE + MAX_VISIBLE_OBJECTS as u32).contains(&id)
            && is_click =>
        {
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
            if let Err(e) = doc.load_and_trace_image(fs, &p) {
                doc.status = format!("Trace failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_TRACE_DEMO if is_click => {
            doc.run_demo_trace();
            SemanticOutcome::Ok
        }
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
        NID_TRACE_INVERT if is_toggle => {
            doc.trace_invert = !doc.trace_invert;
            doc.status = String::from(if doc.trace_invert {
                "Trace Mask: Inverted"
            } else {
                "Trace Mask: Normal (Dark = Cut)"
            });
            SemanticOutcome::Ok
        }
        id if (NID_IMAGE_FILE_ROW_BASE..NID_IMAGE_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32)
            .contains(&id)
            && is_click =>
        {
            let row = (id - NID_IMAGE_FILE_ROW_BASE) as usize;
            if let Some(path) = doc.home_images.get(row).cloned() {
                if let Err(e) = doc.load_and_trace_image(fs, &path) {
                    doc.status = format!("Trace failed: {e}");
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
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
