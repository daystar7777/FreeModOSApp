//! CADStudio Pro — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 50+ labeled interactive CAD controls (`<= 96` nodes) across host and bare-metal FreeModOS.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{CadDoc, CadTool, FocusField, InspectorTab};
use crate::layout::{self, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, STATUS_RECT, VIEWPORT_RECT};

// Stable unique non-zero semantic node IDs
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

pub const NID_TAB_LAYERS: u32 = 50;
pub const NID_TAB_FILES: u32 = 51;
pub const NID_ADD_LAYER: u32 = 52;
pub const NID_LAYER_VIS_BASE: u32 = 60;  // 60..=65
pub const NID_LAYER_LOCK_BASE: u32 = 70; // 70..=75
pub const NID_LAYER_ROW_BASE: u32 = 80;  // 80..=85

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
pub const NID_FILE_ROW_BASE: u32 = 120; // 120..=127

pub const NID_VIEWPORT: u32 = 140;
pub const NID_STATUS: u32 = 141;

/// Build the complete bounded (`<= 96` nodes) OS-Native Semantic UI tree for CADStudio Pro.
pub fn build_semantic_tree(doc: &CadDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();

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

    // 2. Left Tool Rail (16 interactive controls)
    for (i, tool) in CadTool::ALL.iter().copied().enumerate() {
        let lbl = format!("CAD Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + (i as u32), layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.checkbox(NID_OSNAP_END, layout::osnap_end_rect(), "OSNAP Endpoint", doc.osnap.endpoint, true);
    tree.checkbox(NID_OSNAP_MID, layout::osnap_mid_rect(), "OSNAP Midpoint", doc.osnap.midpoint, true);
    tree.checkbox(NID_OSNAP_CEN, layout::osnap_cen_rect(), "OSNAP Center", doc.osnap.center, true);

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
        doc.grid_step_idx + 1 < crate::engine::GRID_STEPS_MM.len(),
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

            let vis_layers = doc.layers.len().min(MAX_VISIBLE_LAYERS);
            for row in 0..vis_layers {
                let l = &doc.layers[row];
                let vis_lbl = format!("Layer Visibility: {}", l.name);
                tree.checkbox(
                    NID_LAYER_VIS_BASE + (row as u32),
                    layout::layer_vis_rect(row),
                    &vis_lbl,
                    l.visible,
                    true,
                );
                let lock_lbl = format!("Layer Lock: {}", l.name);
                tree.checkbox(
                    NID_LAYER_LOCK_BASE + (row as u32),
                    layout::layer_lock_rect(row),
                    &lock_lbl,
                    l.locked,
                    true,
                );
                let cnt = doc.layer_entity_count(&l.name);
                let val = format!(
                    "{} ents | ACI {}{}",
                    cnt,
                    l.aci_color,
                    if l.locked { " [LOCK]" } else { "" }
                );
                tree.list_item(
                    NID_LAYER_ROW_BASE + (row as u32),
                    layout::layer_row_rect(row),
                    &l.name,
                    &val,
                    doc.active_layer == row,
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

            let vis_files = doc.home_files.len().min(MAX_VISIBLE_FILES);
            for row in 0..vis_files {
                let path = &doc.home_files[row];
                let fname = path.rsplit('/').next().unwrap_or(path.as_str());
                tree.list_item(
                    NID_FILE_ROW_BASE + (row as u32),
                    layout::file_row_rect(row),
                    fname,
                    path,
                    doc.file_path == *path,
                );
            }
        }
    }

    // 4. Center Blueprint Viewport Document & Bottom Status Bar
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
    tree.document(
        NID_VIEWPORT,
        VIEWPORT_RECT,
        "CAD Blueprint Viewport (mm)",
        &vp_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `CadDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut CadDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
        NID_ZOOM_FIT if is_click => {
            doc.zoom_fit(VIEWPORT_RECT.width(), VIEWPORT_RECT.height());
            SemanticOutcome::Ok
        }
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
        id if (NID_LAYER_VIS_BASE..NID_LAYER_VIS_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_toggle =>
        {
            let row = (id - NID_LAYER_VIS_BASE) as usize;
            if row < doc.layers.len() {
                doc.toggle_layer_visible(row);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_LAYER_LOCK_BASE..NID_LAYER_LOCK_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_toggle =>
        {
            let row = (id - NID_LAYER_LOCK_BASE) as usize;
            if row < doc.layers.len() {
                doc.toggle_layer_locked(row);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        id if (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + MAX_VISIBLE_LAYERS as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_LAYER_ROW_BASE) as usize;
            if row < doc.layers.len() {
                doc.select_layer(row);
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
        id if (NID_FILE_ROW_BASE..NID_FILE_ROW_BASE + MAX_VISIBLE_FILES as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_FILE_ROW_BASE) as usize;
            if let Some(path) = doc.home_files.get(row).cloned() {
                if let Err(e) = doc.load_dxf_from_fs(fs, &path) {
                    doc.status = format!("Open DXF failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_VIEWPORT => match action {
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
        _ => SemanticOutcome::NotFound,
    }
}
