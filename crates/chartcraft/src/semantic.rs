//! ChartCraft — OS-Native Semantic UI tree builder (`<= 96` nodes, `56` labeled
//! interactive controls, strictly in-bounds and pairwise non-overlapping `Rect`s)
//! and `OP_SEMANTIC_ACT` router (`handle_semantic_act`).

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::ChartDocument;
use crate::layout::{self, CANVAS_RECT, MERMAID_EDITOR_RECT, STATUS_RECT};
use crate::model::{DiagramMode, FocusField, LayoutDir, NodeShape, ACCENT_PALETTE};

// Unique non-zero stable semantic node IDs
pub const NID_PRESET_BASE: u32 = 10; // 10..=13 (4 presets)
pub const NID_LAYOUT_LR: u32 = 14;
pub const NID_LAYOUT_TD: u32 = 15;
pub const NID_ORTHO: u32 = 16;
pub const NID_SNAP: u32 = 17;
pub const NID_ADD_NODE: u32 = 18;
pub const NID_CONNECT_MODE: u32 = 19;
pub const NID_UNDO: u32 = 20;
pub const NID_REDO: u32 = 21;
pub const NID_EXPORT_SVG: u32 = 22;
pub const NID_EXPORT_PNG: u32 = 23;
pub const NID_EXPORT_PDF: u32 = 24;
pub const NID_EXPORT_MMD: u32 = 25;
pub const NID_SAVE: u32 = 26;
pub const NID_LOAD: u32 = 27;

pub const NID_APPLY_MMD: u32 = 30;
pub const NID_SYNC_MMD: u32 = 31;
pub const NID_DEMO_MMD: u32 = 32;
pub const NID_RELOAD_PRESET: u32 = 33;
pub const NID_MERMAID_CODE: u32 = 34;

pub const NID_PREV_NODE: u32 = 40;
pub const NID_NEXT_NODE: u32 = 41;
pub const NID_DEL_NODE: u32 = 42;
pub const NID_NODE_LABEL: u32 = 43;
pub const NID_SHAPE_BASE: u32 = 44; // 44..=48 (5 shapes)
pub const NID_COLOR_BASE: u32 = 50; // 50..=55 (6 accent colors)
pub const NID_NUDGE_LEFT: u32 = 56;
pub const NID_NUDGE_RIGHT: u32 = 57;
pub const NID_NUDGE_UP: u32 = 58;
pub const NID_NUDGE_DOWN: u32 = 59;
pub const NID_DUP_NODE: u32 = 60;

pub const NID_PREV_EDGE: u32 = 62;
pub const NID_NEXT_EDGE: u32 = 63;
pub const NID_DEL_EDGE: u32 = 64;
pub const NID_EDGE_LABEL: u32 = 65;
pub const NID_CYCLE_TARGET: u32 = 66;
pub const NID_CONNECT_TARGET: u32 = 67;
pub const NID_REVERSE_EDGE: u32 = 68;
pub const NID_DASHED_EDGE: u32 = 69;
pub const NID_GRID_TOGGLE: u32 = 70;

pub const NID_PATH_INPUT: u32 = 72;
pub const NID_LOAD_MMD: u32 = 73;
pub const NID_NEW_DIAGRAM: u32 = 74;

pub const NID_CANVAS: u32 = 80;
pub const NID_STATUS: u32 = 81;

/// Build the bounded (`57 <= 96` nodes, `56` interactive controls) OS-Native Semantic Tree.
/// Every node rectangle is strictly inside `880 x 580` and pairwise non-overlapping.
pub fn build_semantic_tree(doc: &ChartDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Top Toolbar (18 interactive controls)
    for (i, mode) in DiagramMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Preset: {} ({})", mode.full_name(), mode.preset_title());
        tree.tab(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            &lbl,
            doc.mode == mode,
            false,
        );
    }
    tree.button(
        NID_LAYOUT_LR,
        layout::layout_lr_rect(),
        "Auto-Layout Left-to-Right (LR)",
        true,
        doc.layout_dir == LayoutDir::Lr,
    );
    tree.button(
        NID_LAYOUT_TD,
        layout::layout_td_rect(),
        "Auto-Layout Top-Down (TD)",
        true,
        doc.layout_dir == LayoutDir::Td,
    );
    tree.checkbox(
        NID_ORTHO,
        layout::ortho_rect(),
        "Orthogonal Arrow Routing",
        doc.orthogonal,
        true,
    );
    tree.checkbox(
        NID_SNAP,
        layout::snap_rect(),
        "Snap to 16px Grid (G)",
        doc.snap_to_grid,
        true,
    );
    tree.button(NID_ADD_NODE, layout::add_node_rect(), "Add Diagram Node", true, false);
    tree.checkbox(
        NID_CONNECT_MODE,
        layout::connect_mode_rect(),
        "Interactive Connect Mode",
        doc.connect_mode,
        doc.nodes.len() >= 2,
    );
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    tree.button(NID_EXPORT_SVG, layout::export_svg_rect(), "Export Vector SVG", true, false);
    tree.button(NID_EXPORT_PNG, layout::export_png_rect(), "Export High-Res PNG", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 PDF 1.4", true, false);
    tree.button(NID_EXPORT_MMD, layout::export_mmd_rect(), "Export Mermaid (.mmd)", true, false);
    tree.button(NID_SAVE, layout::save_proj_rect(), "Save Project (.chart.json)", true, false);
    tree.button(NID_LOAD, layout::load_proj_rect(), "Load Project (.chart.json)", true, false);

    // 2. Bottom Live Mermaid (.mmd) Code Panel (5 interactive controls)
    tree.button(
        NID_APPLY_MMD,
        layout::apply_mmd_rect(),
        "Parse & Apply Mermaid (.mmd)",
        true,
        doc.mermaid_dirty,
    );
    tree.button(
        NID_SYNC_MMD,
        layout::sync_mmd_rect(),
        "Sync Mermaid From Graph",
        true,
        false,
    );
    tree.button(
        NID_DEMO_MMD,
        layout::demo_mmd_rect(),
        "Load Sample Mermaid Snippet",
        true,
        false,
    );
    tree.button(
        NID_RELOAD_PRESET,
        layout::reload_preset_rect(),
        "Reload Active Preset",
        true,
        false,
    );
    let mmd_preview: String = doc
        .mermaid_text
        .lines()
        .take(4)
        .collect::<alloc::vec::Vec<_>>()
        .join(" | ");
    tree.textbox(
        NID_MERMAID_CODE,
        MERMAID_EDITOR_RECT,
        "Live Mermaid (.mmd) Source",
        &mmd_preview,
        doc.focus == FocusField::MermaidCode,
    );

    // 3. Right Inspector (32 interactive controls)
    let has_nodes = !doc.nodes.is_empty();
    let sel_node = doc.selected_node_ref();
    let sel_shape = sel_node.map(|n| n.shape);
    let sel_color = sel_node.map(|n| n.color_idx);
    let node_lbl_val = sel_node.map(|n| n.label.as_str()).unwrap_or("");

    tree.button(NID_PREV_NODE, layout::prev_node_rect(), "Previous Node", has_nodes, false);
    tree.button(NID_NEXT_NODE, layout::next_node_rect(), "Next Node", has_nodes, false);
    tree.button(
        NID_DEL_NODE,
        layout::del_node_rect(),
        "Delete Selected Node",
        doc.nodes.len() > 1 && sel_node.is_some(),
        false,
    );
    tree.textbox(
        NID_NODE_LABEL,
        layout::node_label_rect(),
        "Selected Node Label",
        node_lbl_val,
        doc.focus == FocusField::NodeLabel,
    );

    for (i, shape) in NodeShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Shape: {}", shape.full_name());
        tree.button(
            NID_SHAPE_BASE + i as u32,
            layout::shape_rect(i),
            &lbl,
            sel_node.is_some(),
            sel_shape == Some(shape),
        );
    }
    for (i, acc) in ACCENT_PALETTE.iter().enumerate() {
        let lbl = format!("Accent Color: {}", acc.name);
        tree.button(
            NID_COLOR_BASE + i as u32,
            layout::color_rect(i),
            &lbl,
            sel_node.is_some(),
            sel_color == Some(i),
        );
    }

    tree.button(NID_NUDGE_LEFT, layout::nudge_left_rect(), "Move Node Left", sel_node.is_some(), false);
    tree.button(NID_NUDGE_RIGHT, layout::nudge_right_rect(), "Move Node Right", sel_node.is_some(), false);
    tree.button(NID_NUDGE_UP, layout::nudge_up_rect(), "Move Node Up", sel_node.is_some(), false);
    tree.button(NID_NUDGE_DOWN, layout::nudge_down_rect(), "Move Node Down", sel_node.is_some(), false);
    tree.button(NID_DUP_NODE, layout::dup_node_rect(), "Duplicate Selected Node", sel_node.is_some(), false);

    let has_edges = !doc.edges.is_empty();
    let sel_edge = doc.selected_edge_ref();
    let edge_lbl_val = sel_edge.map(|e| e.label.as_str()).unwrap_or("");
    let target_name = doc
        .connect_target_node()
        .map(|n| n.code_id.as_str())
        .unwrap_or("-");
    let target_btn_lbl = format!("Cycle Link Target (Current: {target_name})");

    tree.button(NID_PREV_EDGE, layout::prev_edge_rect(), "Previous Edge", has_edges, false);
    tree.button(NID_NEXT_EDGE, layout::next_edge_rect(), "Next Edge", has_edges, false);
    tree.button(
        NID_DEL_EDGE,
        layout::del_edge_rect(),
        "Delete Selected Edge",
        sel_edge.is_some(),
        false,
    );
    tree.textbox(
        NID_EDGE_LABEL,
        layout::edge_label_rect(),
        "Selected Edge Label",
        edge_lbl_val,
        doc.focus == FocusField::EdgeLabel,
    );
    tree.button(
        NID_CYCLE_TARGET,
        layout::cycle_target_rect(),
        &target_btn_lbl,
        doc.nodes.len() >= 2,
        false,
    );
    tree.button(
        NID_CONNECT_TARGET,
        layout::connect_target_rect(),
        "Connect Selected Node to Target",
        doc.nodes.len() >= 2 && sel_node.is_some(),
        false,
    );
    tree.button(
        NID_REVERSE_EDGE,
        layout::reverse_edge_rect(),
        "Reverse Edge Direction",
        sel_edge.is_some(),
        false,
    );
    tree.checkbox(
        NID_DASHED_EDGE,
        layout::dashed_edge_rect(),
        "Dashed Edge Style",
        sel_edge.map(|e| e.dashed).unwrap_or(false),
        sel_edge.is_some(),
    );
    tree.checkbox(
        NID_GRID_TOGGLE,
        layout::grid_toggle_rect(),
        "Show Canvas Dot Grid",
        doc.show_grid,
        true,
    );

    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_LOAD_MMD, layout::load_mmd_rect(), "Load Mermaid (.mmd)", true, false);
    tree.button(NID_NEW_DIAGRAM, layout::new_diagram_rect(), "New Minimal Diagram", true, false);

    // 4. Visual Diagram Canvas Document & Status Bar (1 interactive + 1 status)
    let sel_desc = sel_node
        .map(|n| format!("{}[{}]({},{})", n.code_id, n.shape.short_label(), n.x, n.y))
        .unwrap_or_else(|| String::from("none"));
    let canvas_val = format!(
        "{} {} | {}N {}E | {} | Snap:{} | Sel:{}",
        doc.mode.full_name(),
        doc.layout_dir.code(),
        doc.nodes.len(),
        doc.edges.len(),
        if doc.orthogonal { "Ortho" } else { "Direct" },
        if doc.snap_to_grid { "16px" } else { "Off" },
        sel_desc
    );
    tree.document(
        NID_CANVAS,
        CANVAS_RECT,
        "Diagram Visual Canvas",
        &canvas_val,
        doc.focus == FocusField::None,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `ChartDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut ChartDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        id if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&id) && is_click => {
            doc.load_preset(DiagramMode::from_index((id - NID_PRESET_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_LAYOUT_LR if is_click => {
            doc.apply_auto_layout(LayoutDir::Lr);
            SemanticOutcome::Ok
        }
        NID_LAYOUT_TD if is_click => {
            doc.apply_auto_layout(LayoutDir::Td);
            SemanticOutcome::Ok
        }
        NID_ORTHO if is_toggle => {
            doc.toggle_orthogonal();
            SemanticOutcome::Ok
        }
        NID_SNAP if is_toggle => {
            doc.toggle_snap();
            SemanticOutcome::Ok
        }
        NID_ADD_NODE if is_click => {
            let _ = doc.add_node(None, None);
            SemanticOutcome::Ok
        }
        NID_CONNECT_MODE if is_toggle => {
            doc.toggle_connect_mode();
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
        NID_EXPORT_SVG if is_click => {
            if let Err(e) = doc.export_svg_to_fs(fs) {
                doc.status = format!("SVG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PNG if is_click => {
            if let Err(e) = doc.export_png_to_fs(fs) {
                doc.status = format!("PNG export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = doc.export_pdf_to_fs(fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MMD if is_click => {
            if let Err(e) = doc.export_mmd_to_fs(fs) {
                doc.status = format!("Mermaid export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            if let Err(e) = doc.save_project_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = doc.load_project_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }

        NID_APPLY_MMD if is_click => {
            if let Err(e) = doc.apply_mermaid_text() {
                doc.status = format!("Mermaid parse error: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SYNC_MMD if is_click => {
            doc.sync_mermaid_from_graph();
            doc.status = String::from("Synced Mermaid code from canvas");
            SemanticOutcome::Ok
        }
        NID_DEMO_MMD if is_click => {
            doc.load_next_demo_mermaid();
            SemanticOutcome::Ok
        }
        NID_RELOAD_PRESET if is_click => {
            doc.load_preset(doc.mode);
            SemanticOutcome::Ok
        }
        NID_MERMAID_CODE => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::MermaidCode;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                doc.mermaid_text = String::from(val);
                doc.mermaid_scroll = 0;
                if let Err(e) = doc.apply_mermaid_text() {
                    doc.mermaid_dirty = true;
                    doc.status = format!("Mermaid parse error: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_PREV_NODE if is_click => {
            doc.select_prev_node();
            SemanticOutcome::Ok
        }
        NID_NEXT_NODE if is_click => {
            doc.select_next_node();
            SemanticOutcome::Ok
        }
        NID_DEL_NODE if is_click => {
            doc.delete_selected_node();
            SemanticOutcome::Ok
        }
        NID_NODE_LABEL => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::NodeLabel;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                doc.set_selected_node_label(val);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_SHAPE_BASE..NID_SHAPE_BASE + 5).contains(&id) && is_click => {
            doc.set_selected_node_shape(NodeShape::from_index((id - NID_SHAPE_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_COLOR_BASE..NID_COLOR_BASE + 6).contains(&id) && is_click => {
            doc.set_selected_node_color((id - NID_COLOR_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_NUDGE_LEFT if is_click => {
            doc.nudge_selected_node(-1, 0);
            SemanticOutcome::Ok
        }
        NID_NUDGE_RIGHT if is_click => {
            doc.nudge_selected_node(1, 0);
            SemanticOutcome::Ok
        }
        NID_NUDGE_UP if is_click => {
            doc.nudge_selected_node(0, -1);
            SemanticOutcome::Ok
        }
        NID_NUDGE_DOWN if is_click => {
            doc.nudge_selected_node(0, 1);
            SemanticOutcome::Ok
        }
        NID_DUP_NODE if is_click => {
            let _ = doc.duplicate_selected_node();
            SemanticOutcome::Ok
        }

        NID_PREV_EDGE if is_click => {
            doc.select_prev_edge();
            SemanticOutcome::Ok
        }
        NID_NEXT_EDGE if is_click => {
            doc.select_next_edge();
            SemanticOutcome::Ok
        }
        NID_DEL_EDGE if is_click => {
            doc.delete_selected_edge();
            SemanticOutcome::Ok
        }
        NID_EDGE_LABEL => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::EdgeLabel;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                doc.set_selected_edge_label(val);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CYCLE_TARGET if is_click => {
            doc.cycle_connect_target();
            SemanticOutcome::Ok
        }
        NID_CONNECT_TARGET if is_click => {
            let lbl = doc
                .selected_edge_ref()
                .map(|e| e.label.clone())
                .filter(|s| !s.trim().is_empty());
            let _ = doc.connect_selected_to_target(lbl.as_deref());
            SemanticOutcome::Ok
        }
        NID_REVERSE_EDGE if is_click => {
            doc.reverse_selected_edge();
            SemanticOutcome::Ok
        }
        NID_DASHED_EDGE if is_toggle => {
            doc.toggle_selected_edge_dashed();
            SemanticOutcome::Ok
        }
        NID_GRID_TOGGLE if is_toggle => {
            doc.toggle_grid();
            SemanticOutcome::Ok
        }

        NID_PATH_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::FilePath;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                let trimmed = val.trim();
                if !trimmed.is_empty() {
                    doc.file_path = String::from(trimmed);
                    doc.status = format!("Path set -> {}", doc.file_path);
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD_MMD if is_click => {
            if let Err(e) = doc.load_mmd_from_fs(fs) {
                doc.status = format!("Load .mmd failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_NEW_DIAGRAM if is_click => {
            doc.new_minimal_diagram();
            SemanticOutcome::Ok
        }

        NID_CANVAS => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(val) => {
                if let Err(e) = doc.exec_canvas_command(val) {
                    doc.status = format!("Canvas cmd error: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.select_next_node();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
