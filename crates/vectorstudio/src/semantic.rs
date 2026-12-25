//! VectorStudio Pro — OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::{
    swatch_name, AlignKind, Document, FocusField, InspectorTab, SWATCH_COUNT, Tool,
};
use crate::geom::shape_bbox;
use crate::layout::{
    self, MAX_VISIBLE_FILES, MAX_VISIBLE_LAYERS, MAX_VISIBLE_SHAPES, STATUS_RECT, VIEWPORT_RECT,
};

// Stable unique non-zero semantic node IDs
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
pub const NID_LAYER_ROW_BASE: u32 = 100; // 100..=103
pub const NID_SHAPE_ROW_BASE: u32 = 110; // 110..=113
pub const NID_SHAPE_SCROLL_UP: u32 = 118;
pub const NID_SHAPE_SCROLL_DOWN: u32 = 119;

pub const NID_FILES_SAVE: u32 = 120;
pub const NID_FILES_LOAD: u32 = 121;
pub const NID_FILES_REFRESH: u32 = 122;
pub const NID_FILES_PNG: u32 = 123;
pub const NID_FILES_PDF: u32 = 124;
pub const NID_FILE_ROW_BASE: u32 = 130; // 130..=137

pub const NID_ARTBOARD: u32 = 140;
pub const NID_STATUS: u32 = 141;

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

/// Build the complete bounded (`<= 96` nodes) OS-Native Semantic UI tree for VectorStudio Pro.
pub fn build_semantic_tree(doc: &Document) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_sel = doc.selected.is_some();

    // 1. Top Toolbar (22 nodes)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Artboard", true, false);
    tree.button(NID_OPEN, layout::open_btn_rect(), "Open /home Files", true, doc.inspector_tab == InspectorTab::Files);
    tree.button(NID_SAVE_SVG, layout::save_svg_rect(), "Save SVG", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export PNG", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export PDF", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo", doc.can_redo(), false);
    tree.button(NID_DUP, layout::dup_rect(), "Duplicate Object", has_sel, false);
    tree.button(NID_DEL, layout::del_rect(), "Delete Object", has_sel, false);
    tree.button(NID_FRONT, layout::front_rect(), "Bring to Front", has_sel, false);
    tree.button(NID_BACK, layout::back_rect(), "Send to Back", has_sel, false);

    for (i, align) in AlignKind::ALL.iter().copied().enumerate() {
        tree.button(NID_ALIGN_BASE + (i as u32), layout::align_rect(i), align.name(), has_sel, false);
    }

    tree.button(NID_ROT15, layout::rot15_rect(), "Rotate +15 deg", has_sel, false);
    tree.button(NID_SCALE_DOWN, layout::scale_down_rect(), "Scale Down", has_sel, false);
    tree.button(NID_SCALE_UP, layout::scale_up_rect(), "Scale Up", has_sel, false);

    tree.checkbox(NID_SNAP, layout::snap_rect(), "Snap Grid", doc.snap_grid, true);
    tree.checkbox(NID_HANDLES, layout::handles_rect(), "Show Bezier Handles", doc.show_handles, true);

    // 2. Left Tool Strip (29 nodes)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(NID_TOOL_BASE + (i as u32), layout::tool_rect(i), &lbl, true, doc.tool == tool);
    }
    tree.checkbox(NID_GRAD_TOGGLE, layout::grad_toggle_rect(), "Linear Gradient Fill", doc.use_gradient, true);
    tree.button(NID_STROKE_W_DOWN, layout::stroke_w_down_rect(), "Decrease Stroke Width", doc.stroke_width > 0.0, false);
    tree.button(NID_STROKE_W_UP, layout::stroke_w_up_rect(), "Increase Stroke Width", doc.stroke_width < 16.0, false);
    tree.button(
        NID_ARTBOARD_THEME,
        layout::artboard_theme_rect(),
        if doc.artboard_dark { "Artboard: Dark" } else { "Artboard: Light" },
        true,
        doc.artboard_dark,
    );
    tree.button(
        NID_STAR_POLY_MODE,
        layout::star_poly_mode_rect(),
        if doc.star_mode { "Shape: 5-Pt Star" } else { "Shape: Hexagon" },
        true,
        doc.star_mode,
    );

    for i in 0..SWATCH_COUNT {
        let flbl = format!("Fill Color: {}", swatch_name(i));
        tree.button(NID_FILL_SWATCH_BASE + (i as u32), layout::fill_swatch_rect(i), &flbl, true, doc.fill_idx == i);
        let slbl = format!("Stroke Color: {}", swatch_name(i));
        tree.button(NID_STROKE_SWATCH_BASE + (i as u32), layout::stroke_swatch_rect(i), &slbl, true, doc.stroke_idx == i);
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
            tree.button(NID_ADD_LAYER, layout::add_layer_rect(), "Add Layer", true, false);

            let vis_layers = doc.layers.len().min(MAX_VISIBLE_LAYERS);
            for row in 0..vis_layers {
                let layer = &doc.layers[row];
                let vis_lbl = format!("Toggle Layer Visibility: {}", layer.name);
                tree.checkbox(
                    NID_LAYER_VIS_BASE + (row as u32),
                    layout::layer_vis_rect(row),
                    &vis_lbl,
                    layer.visible,
                    true,
                );
                let val = format!("{} objs{}", layer.shapes.len(), if layer.visible { "" } else { " (hidden)" });
                tree.list_item(
                    NID_LAYER_ROW_BASE + (row as u32),
                    layout::layer_row_rect(row),
                    &layer.name,
                    &val,
                    doc.active_layer == row,
                );
            }

            let max_scroll = doc.max_shape_scroll();
            let scroll = doc.shape_scroll.min(max_scroll);
            tree.button(
                NID_SHAPE_SCROLL_UP,
                layout::shape_scroll_up_rect(),
                "Scroll Objects Up",
                scroll > 0,
                false,
            );
            tree.button(
                NID_SHAPE_SCROLL_DOWN,
                layout::shape_scroll_down_rect(),
                "Scroll Objects Down",
                scroll < max_scroll,
                false,
            );

            let vis_shapes = visible_active_shapes(doc);
            if let Some(layer) = doc.layers.get(doc.active_layer) {
                for row in 0..vis_shapes {
                    let rev_idx = layer.shapes.len() - 1 - (scroll + row);
                    let sh = &layer.shapes[rev_idx];
                    let val = format!("{} #{}", sh.kind.type_name(), sh.id);
                    tree.list_item(
                        NID_SHAPE_ROW_BASE + (row as u32),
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
            tree.label_val(NID_SELECTED_INFO, layout::selected_info_rect(), "Selection", &sel_summary);

            tree.button(NID_OPACITY_DOWN, layout::opacity_down_rect(), "Decrease Opacity", has_sel, false);
            tree.button(NID_OPACITY_UP, layout::opacity_up_rect(), "Increase Opacity", has_sel, false);
            tree.button(NID_GRAD_ANGLE, layout::prop_grad_angle_rect(), "Rotate Gradient +45 deg", true, false);

            tree.textbox(
                NID_TEXT_INPUT,
                layout::text_input_rect(),
                "Text Content",
                doc.selected_text_content(),
                doc.focus == FocusField::TextContent,
            );

            let pen_btn_lbl = if !doc.pen_draft.is_empty() {
                format!("Finish Pen Path ({} pts)", doc.pen_draft.len())
            } else {
                format!("Add {} Shape", doc.tool.name())
            };
            tree.button(NID_FINISH_PEN_OR_ADD, layout::finish_pen_or_add_rect(), &pen_btn_lbl, true, false);

            tree.textbox(
                NID_FILENAME,
                layout::filename_quick_rect(),
                "SVG File Path",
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
            tree.button(NID_FILES_REFRESH, layout::files_refresh_rect(), "Refresh /home", true, false);
            tree.button(NID_FILES_PNG, layout::files_export_png_rect(), "Export PNG File", true, false);
            tree.button(NID_FILES_PDF, layout::files_export_pdf_rect(), "Export PDF File", true, false);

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

    // 4. Center Artboard Document & Status Bar (2 nodes)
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
    tree.document(
        NID_ARTBOARD,
        VIEWPORT_RECT,
        "Vector Artboard",
        &art_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `Document` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut Document,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
            if let Err(e) = doc.save_svg_to_fs(fs) {
                doc.status = format!("Save SVG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG | NID_FILES_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("Export PNG failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF | NID_FILES_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("Export PDF failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_FILES_LOAD if is_click => {
            let path = doc.normalized_svg_path();
            if let Err(e) = doc.open_svg_from_fs(fs, &path) {
                doc.status = format!("Open failed: {e}");
            }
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
            doc.status = String::from(if doc.snap_grid { "Snap Grid ON" } else { "Snap Grid OFF" });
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
        NID_GRAD_TOGGLE if is_toggle => {
            doc.toggle_gradient();
            SemanticOutcome::Ok
        }
        NID_STROKE_W_DOWN if is_click => {
            doc.adjust_stroke_width(-1.0);
            SemanticOutcome::Ok
        }
        NID_STROKE_W_UP if is_click => {
            doc.adjust_stroke_width(1.0);
            SemanticOutcome::Ok
        }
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
        NID_SHAPE_SCROLL_UP if is_click => {
            doc.scroll_shapes(-1);
            SemanticOutcome::Ok
        }
        NID_SHAPE_SCROLL_DOWN if is_click => {
            doc.scroll_shapes(1);
            SemanticOutcome::Ok
        }
        id if (NID_SHAPE_ROW_BASE..NID_SHAPE_ROW_BASE + MAX_VISIBLE_SHAPES as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_SHAPE_ROW_BASE) as usize;
            if let Some(sid) = shape_id_for_row(doc, row) {
                doc.select_shape(Some(sid));
                doc.status = format!("Selected shape #{sid}");
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_OPACITY_DOWN if is_click => {
            doc.adjust_opacity(-10);
            SemanticOutcome::Ok
        }
        NID_OPACITY_UP if is_click => {
            doc.adjust_opacity(10);
            SemanticOutcome::Ok
        }
        NID_GRAD_ANGLE if is_click => {
            doc.step_gradient_angle();
            SemanticOutcome::Ok
        }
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
                if let Err(e) = doc.open_svg_from_fs(fs, &path) {
                    doc.status = format!("Open failed: {e}");
                }
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_ARTBOARD => match action {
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
        _ => SemanticOutcome::NotFound,
    }
}
