//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router for DrawBoard.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    fill_color_name, stroke_color_name, CanvasTheme, Document, StrokeStyle, Tool,
};
use crate::layout::{self, CANVAS_RECT, MAX_VISIBLE_LAYERS, SWATCH_COUNT, TOOL_COUNT};

// Stable semantic node IDs (non-zero, unique):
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

// 120..139: Canvas document & live readable status/selection readouts
pub const NID_CANVAS: u32 = 120;
pub const NID_SELECTED_INFO: u32 = 121;
pub const NID_STATUS: u32 = 122;
pub const NID_LAYERS_SUMMARY: u32 = 123;

/// Side-effect requested by a semantic action that requires OS VFS I/O on FreeModOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    SaveScene,
    ExportSvg,
}

/// Build the complete OS-Native Semantic UI tree from the exact window-local rects painted by DrawBoard.
pub fn build_semantic_tree(doc: &Document, layer_scroll: usize) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // 7. Layers summary, scroll controls, Clear button, and visible layer rows
    let total = doc.elements.len();
    let max_scroll = total.saturating_sub(MAX_VISIBLE_LAYERS);
    let scroll = layer_scroll.min(max_scroll);
    let visible = total.saturating_sub(scroll).min(MAX_VISIBLE_LAYERS);

    let layers_val = if total == 0 {
        format!("0 total")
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
        tree.list_item(
            NID_LAYER_ROW_BASE + (row as u32),
            layout::layer_row_rect(row),
            &lbl,
            &val,
            doc.selected == Some(el.id),
        );
    }

    // 8. Canvas document & floating zoom controls
    let canvas_val = format!(
        "{} | {} objs | Tool: {} | Theme: {} | Zoom: {}%",
        doc.preset.label(),
        total,
        doc.tool.name(),
        doc.canvas_theme.name(),
        doc.zoom_pct
    );
    tree.document(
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
    let z_reset_lbl = format!("Reset Zoom ({}%)", doc.zoom_pct);
    tree.button(
        NID_ZOOM_RESET,
        layout::zoom_label_rect(),
        &z_reset_lbl,
        true,
        false,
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

/// Dispatch an incoming `OP_SEMANTIC_ACT` against DrawBoard state and report any OS VFS side-effect.
pub fn handle_semantic_act_with_effect(
    doc: &mut Document,
    layer_scroll: &mut usize,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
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
                let title = alloc::string::String::from(doc.elements[idx].display_title());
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
        NID_LAYERS_UP => match action {
            SemanticAction::Invoke => {
                *layer_scroll = layer_scroll.saturating_sub(1);
                doc.set_status("Scrolled layers up", false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_LAYERS_DOWN => match action {
            SemanticAction::Invoke => {
                let max_s = doc.elements.len().saturating_sub(MAX_VISIBLE_LAYERS);
                *layer_scroll = (*layer_scroll + 1).min(max_s);
                doc.set_status("Scrolled layers down", false);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_OUT => match action {
            SemanticAction::Invoke => {
                doc.zoom_out();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_RESET => match action {
            SemanticAction::Invoke => {
                doc.reset_view();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NID_ZOOM_IN => match action {
            SemanticAction::Invoke => {
                doc.zoom_in();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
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
                        let title = alloc::string::String::from(el.display_title());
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
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};
    use crate::engine::{PresetKind, ShapeKind};
    use crate::layout::{WIN_H, WIN_W};

    #[test]
    fn semantic_tree_valid_across_default_and_alternate_states() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        doc.ensure_layer_scroll(&mut scroll);

        // 1. Default state (OS Arch, Dark)
        let t_default = build_semantic_tree(&doc, scroll);
        t_default.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_default.len(), 55);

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
        assert!(t_default.find(NID_STATUS).unwrap().value.contains("OS Architecture"));
        assert!(t_default.find(NID_SELECTED_INFO).unwrap().value.contains("uitk Client"));

        // 2. Alternate state: CI Pipeline + Paper + Label focused + zoomed
        doc.load_preset(PresetKind::CiPipeline, true);
        doc.canvas_theme = CanvasTheme::Paper;
        doc.set_editing_label(true);
        doc.zoom_in();
        doc.ensure_layer_scroll(&mut scroll);
        let t_alt = build_semantic_tree(&doc, scroll);
        t_alt.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t_default.fingerprint(), t_alt.fingerprint());
        assert_ne!(t_alt.find(NID_THEME).unwrap().states & ST_CHECKED, 0);
        assert_ne!(t_alt.find(NID_LABEL_INPUT).unwrap().states & ST_FOCUSED, 0);
        assert_eq!(t_alt.find(NID_LABEL_INPUT).unwrap().value, "cargo test");

        // 3. MindMap state
        doc.load_preset(PresetKind::MindMap, true);
        scroll = 0;
        let t_mind = build_semantic_tree(&doc, scroll);
        t_mind.assert_valid(WIN_W as i32, WIN_H as i32);

        // 4. Empty cleared canvas state
        doc.clear_all();
        scroll = 0;
        let t_empty = build_semantic_tree(&doc, scroll);
        t_empty.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_empty.len(), 48);
        assert!(t_empty.find(NID_LAYER_ROW_BASE).is_none());
    }

    #[test]
    fn semantic_actions_invoke_toggle_select_setvalue_focus_and_not_found() {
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
            handle_semantic_act(&mut doc, &mut scroll, NID_LABEL_INPUT, SemanticAction::Focus),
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
            handle_semantic_act(&mut doc, &mut scroll, NID_LAYER_ROW_BASE, SemanticAction::Select),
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
            handle_semantic_act(&mut doc, &mut scroll, NID_WIDTH_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().stroke_width, 3);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_STYLE_BASE + 1, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.selected_element().unwrap().style, StrokeStyle::Dashed);

        // Zero-coordinate shape creation via Tool Select + Canvas Invoke
        let count_before = doc.elements.len();
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_TOOL_BASE + 3, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.tool, Tool::Diamond);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_CANVAS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.elements.len(), count_before + 1);
        assert_eq!(doc.selected_element().unwrap().kind, ShapeKind::Diamond);

        // Zoom in / reset / export SVG / save effects
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_ZOOM_IN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 125);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_ZOOM_RESET, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(doc.zoom_pct, 100);

        let (out_svg, eff_svg) =
            handle_semantic_act_with_effect(&mut doc, &mut scroll, NID_EXPORT_SVG, SemanticAction::Invoke);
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

        // Final tree stays completely valid after all mutations
        let t_final = build_semantic_tree(&doc, scroll);
        t_final.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_ne!(t_final.find(NID_TOOL_BASE).unwrap().states & ST_SELECTED, 0);
    }

    #[test]
    fn layer_scroll_controls_and_auto_scroll_keep_selection_visible() {
        let mut doc = Document::new();
        let mut scroll = 0usize;
        // Initial selection is 'uitk Client' (index 1 of 11 -> rev_idx 9)
        doc.ensure_layer_scroll(&mut scroll);
        assert!(scroll > 0);
        let tree = build_semantic_tree(&doc, scroll);
        let selected_rows = tree
            .nodes()
            .iter()
            .filter(|n| {
                (NID_LAYER_ROW_BASE..NID_LAYER_ROW_BASE + (MAX_VISIBLE_LAYERS as u32)).contains(&n.id)
                    && (n.states & ST_SELECTED) != 0
            })
            .count();
        assert_eq!(selected_rows, 1, "selected element must appear in visible layer rows");

        // Scroll up and down via semantic controls
        let prev_scroll = scroll;
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_LAYERS_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(scroll, prev_scroll - 1);
        assert_eq!(
            handle_semantic_act(&mut doc, &mut scroll, NID_LAYERS_DOWN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(scroll, prev_scroll);
    }
}
