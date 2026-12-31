//! ChartCraft — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router (`handle_semantic_act`).
//!
//! Guarantees:
//! - Reserved `NID_APP_CTL` (`id=1`, `Role::Command`, `CAP_COMMAND | CAP_SET_VALUE`)
//! - `<= 96` total nodes (`59` labeled interactive controls), every interactive node carries
//!   `CAP_*` capability bits, hierarchical `parent_id` links (`Role::Canvas`, `Role::Slider`,
//!   `Role::ScrollArea`, `Role::Panel`, `Role::Document`)
//! - Strictly in-bounds and pairwise non-overlapping `Rect`s
//! - Handles ALL 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`, `Focus`,
//!   `Scroll`, `Adjust`, `Command`) + `SetValue` fallback on `NID_APP_CTL` and `NID_CANVAS`!

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{now_ms, ChartDocument};
use crate::layout::{self, APP_CTL_RECT, CANVAS_RECT, MERMAID_EDITOR_RECT, STATUS_RECT};
use crate::model::{DiagramMode, FocusField, LayoutDir, NodeShape, ACCENT_PALETTE};

// Unique non-zero stable semantic node IDs (NID_APP_CTL = 1 is reserved!)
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
pub const NID_MERMAID_CODE: u32 = 34; // Role::Document child of NID_MERMAID_SCROLL
pub const NID_MERMAID_SCROLL: u32 = 35; // Role::ScrollArea parent for Mermaid editor
pub const NID_NODE_PANEL: u32 = 38; // Role::Panel parent for node controls
pub const NID_EDGE_PANEL: u32 = 39; // Role::Panel parent for edge controls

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

pub const NID_CANVAS: u32 = 80; // Role::Canvas (CAP_COMMAND | CAP_SCROLL | CAP_SET_VALUE | CAP_INVOKE)
pub const NID_STATUS: u32 = 81;
pub const NID_NODE_SLIDER: u32 = 82; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE) active node index

/// Complete declarative Semantic Control v3 command surface for ChartCraft.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<flowchart|sequence|erd|architecture|0..3>",
        summary: "Load built-in diagram preset",
    },
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Create fresh 2-node minimal diagram",
    },
    CommandSpec {
        verb: "layout",
        args: "<lr|td>",
        summary: "Apply LR or TD topological auto-layout",
    },
    CommandSpec {
        verb: "ortho",
        args: "<on|off|toggle>",
        summary: "Toggle orthogonal arrow routing",
    },
    CommandSpec {
        verb: "snap",
        args: "<on|off|toggle>",
        summary: "Toggle 16px grid snapping",
    },
    CommandSpec {
        verb: "grid",
        args: "<on|off|toggle>",
        summary: "Toggle canvas dot grid",
    },
    CommandSpec {
        verb: "connect.mode",
        args: "<on|off|toggle>",
        summary: "Toggle interactive canvas connect mode",
    },
    CommandSpec {
        verb: "node.add",
        args: "[shape=<S>] [label=<TEXT>]",
        summary: "Add a diagram node",
    },
    CommandSpec {
        verb: "node.select",
        args: "<id|code|prev|next>",
        summary: "Select diagram node",
    },
    CommandSpec {
        verb: "node.label",
        args: "<TEXT>",
        summary: "Rename selected node label",
    },
    CommandSpec {
        verb: "node.shape",
        args: "<rect|rounded|diamond|cylinder|stadium>",
        summary: "Change selected node shape",
    },
    CommandSpec {
        verb: "node.color",
        args: "<0..5|name>",
        summary: "Set selected node accent color",
    },
    CommandSpec {
        verb: "node.move",
        args: "<x=<N> y=<N> | dx=<N> dy=<N>>",
        summary: "Move or nudge selected node",
    },
    CommandSpec {
        verb: "node.dup",
        args: "",
        summary: "Duplicate selected node",
    },
    CommandSpec {
        verb: "node.del",
        args: "",
        summary: "Delete selected node and edges",
    },
    CommandSpec {
        verb: "edge.connect",
        args: "from=<ID> to=<ID> [label=<TEXT>]",
        summary: "Connect two nodes with an edge",
    },
    CommandSpec {
        verb: "edge.select",
        args: "<prev|next|idx>",
        summary: "Select diagram edge",
    },
    CommandSpec {
        verb: "edge.label",
        args: "<TEXT>",
        summary: "Set selected edge label",
    },
    CommandSpec {
        verb: "edge.reverse",
        args: "",
        summary: "Reverse selected edge direction",
    },
    CommandSpec {
        verb: "edge.dashed",
        args: "<on|off|toggle>",
        summary: "Toggle dashed style on edge",
    },
    CommandSpec {
        verb: "edge.del",
        args: "",
        summary: "Delete selected edge",
    },
    CommandSpec {
        verb: "mermaid.set",
        args: "<MERMAID_CODE>",
        summary: "Parse and apply Mermaid source",
    },
    CommandSpec {
        verb: "mermaid.sync",
        args: "",
        summary: "Sync Mermaid code from graph",
    },
    CommandSpec {
        verb: "mermaid.demo",
        args: "",
        summary: "Load next demo Mermaid snippet",
    },
    CommandSpec {
        verb: "mermaid.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll Mermaid source editor",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit (24-level stack)",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "path",
        args: "<filepath>",
        summary: "Set project file path",
    },
    CommandSpec {
        verb: "save",
        args: "[path]",
        summary: "Save project (.chart.json)",
    },
    CommandSpec {
        verb: "load",
        args: "[path]",
        summary: "Load project (.chart.json)",
    },
    CommandSpec {
        verb: "load.mmd",
        args: "",
        summary: "Load Mermaid (.mmd) from disk",
    },
    CommandSpec {
        verb: "export",
        args: "<svg|png|pdf|mmd>",
        summary: "Export SVG, PNG, PDF, or Mermaid",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh active diagram summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for ChartCraft.
pub fn schema_json(doc: &ChartDocument) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("chartcraft", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the bounded (`62 <= 96` nodes, `59` interactive controls) OS-Native Semantic Tree v3.
/// Every node rectangle is strictly inside `880 x 580` and pairwise non-overlapping.
pub fn build_semantic_tree(doc: &ChartDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} {} | {}N {}E | {}",
        doc.mode.full_name(),
        doc.layout_dir.code(),
        doc.nodes.len(),
        doc.edges.len(),
        doc.status
    );
    tree.app_control(APP_CTL_RECT, "ChartCraft Control", &ctl_summary);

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

    // 2. Bottom Live Mermaid (.mmd) Code Panel (ScrollArea parent + 5 interactive controls)
    let mmd_lines = doc.mermaid_text.lines().count().max(1);
    let mmd_scroll_val = format!(
        "line {}/{}{}",
        doc.mermaid_scroll + 1,
        mmd_lines,
        if doc.mermaid_dirty { " [edited]" } else { "" }
    );
    tree.scrollarea(
        NID_MERMAID_SCROLL,
        layout::mermaid_scroll_hdr_rect(),
        "Mermaid Code Scroll",
        &mmd_scroll_val,
    );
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
        .skip(doc.mermaid_scroll)
        .take(4)
        .collect::<Vec<_>>()
        .join(" | ");
    let mut mmd_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL;
    if doc.focus == FocusField::MermaidCode {
        mmd_st |= ST_FOCUSED;
    }
    tree.push_child(
        NID_MERMAID_CODE,
        NID_MERMAID_SCROLL,
        Role::Document,
        mmd_st,
        MERMAID_EDITOR_RECT,
        "Live Mermaid (.mmd) Source",
        &mmd_preview,
    );

    // 3. Right Inspector (hierarchical Panels + 32 interactive controls + Active Node Slider)
    let has_nodes = !doc.nodes.is_empty();
    let sel_node = doc.selected_node_ref();
    let sel_shape = sel_node.map(|n| n.shape);
    let sel_color = sel_node.map(|n| n.color_idx);
    let node_lbl_val = sel_node.map(|n| n.label.as_str()).unwrap_or("");
    let node_panel_val = sel_node
        .map(|n| format!("{} ({}/{})", n.code_id, doc.selected_node_1based_index(), doc.nodes.len()))
        .unwrap_or_else(|| String::from("none"));
    tree.panel(
        NID_NODE_PANEL,
        layout::node_inspector_hdr_rect(),
        "Node Inspector",
        &node_panel_val,
    );

    tree.button(NID_PREV_NODE, layout::prev_node_rect(), "Previous Node", has_nodes, false);
    tree.button(NID_NEXT_NODE, layout::next_node_rect(), "Next Node", has_nodes, false);
    tree.button(
        NID_DEL_NODE,
        layout::del_node_rect(),
        "Delete Selected Node",
        doc.nodes.len() > 1 && sel_node.is_some(),
        false,
    );
    let mut nlbl_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE;
    if doc.focus == FocusField::NodeLabel {
        nlbl_st |= ST_FOCUSED;
    }
    tree.push_child(
        NID_NODE_LABEL,
        NID_NODE_PANEL,
        Role::Textbox,
        nlbl_st,
        layout::node_label_rect(),
        "Selected Node Label",
        node_lbl_val,
    );

    for (i, shape) in NodeShape::ALL.iter().copied().enumerate() {
        let lbl = format!("Shape: {}", shape.full_name());
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
        if sel_node.is_some() {
            st |= ST_ENABLED;
        }
        if sel_shape == Some(shape) {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_SHAPE_BASE + i as u32,
            NID_NODE_PANEL,
            Role::Button,
            st,
            layout::shape_rect(i),
            &lbl,
            "",
        );
    }
    for (i, acc) in ACCENT_PALETTE.iter().enumerate() {
        let lbl = format!("Accent Color: {}", acc.name);
        let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
        if sel_node.is_some() {
            st |= ST_ENABLED;
        }
        if sel_color == Some(i) {
            st |= ST_SELECTED;
        }
        tree.push_child(
            NID_COLOR_BASE + i as u32,
            NID_NODE_PANEL,
            Role::Button,
            st,
            layout::color_rect(i),
            &lbl,
            "",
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

    tree.panel(
        NID_EDGE_PANEL,
        layout::edge_inspector_hdr_rect(),
        "Edge Inspector",
        &format!("{} edges", doc.edges.len()),
    );
    tree.button(NID_PREV_EDGE, layout::prev_edge_rect(), "Previous Edge", has_edges, false);
    tree.button(NID_NEXT_EDGE, layout::next_edge_rect(), "Next Edge", has_edges, false);
    tree.button(
        NID_DEL_EDGE,
        layout::del_edge_rect(),
        "Delete Selected Edge",
        sel_edge.is_some(),
        false,
    );
    let mut elbl_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE;
    if doc.focus == FocusField::EdgeLabel {
        elbl_st |= ST_FOCUSED;
    }
    tree.push_child(
        NID_EDGE_LABEL,
        NID_EDGE_PANEL,
        Role::Textbox,
        elbl_st,
        layout::edge_label_rect(),
        "Selected Edge Label",
        edge_lbl_val,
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
    let mut rev_st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE;
    if sel_edge.is_some() {
        rev_st |= ST_ENABLED;
    }
    tree.push_child(
        NID_REVERSE_EDGE,
        NID_EDGE_PANEL,
        Role::Button,
        rev_st,
        layout::reverse_edge_rect(),
        "Reverse Edge Direction",
        "",
    );
    let mut dash_st = ST_VISIBLE | ST_INTERACTIVE | CAP_TOGGLE;
    if sel_edge.is_some() {
        dash_st |= ST_ENABLED;
    }
    if sel_edge.map(|e| e.dashed).unwrap_or(false) {
        dash_st |= ST_CHECKED;
    }
    tree.push_child(
        NID_DASHED_EDGE,
        NID_EDGE_PANEL,
        Role::Checkbox,
        dash_st,
        layout::dashed_edge_rect(),
        "Dashed Edge Style",
        "",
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

    // Active Node Index Slider (Role::Slider, CAP_ADJUST | CAP_SET_VALUE)
    let slider_val = format!(
        "{}/{} ({})",
        doc.selected_node_1based_index(),
        doc.nodes.len(),
        sel_node.map(|n| n.code_id.as_str()).unwrap_or("-")
    );
    tree.slider(
        NID_NODE_SLIDER,
        layout::summary_badge_rect(),
        "Active Node Selector",
        &slider_val,
        has_nodes,
        false,
    );

    // 4. Visual Diagram Canvas (Role::Canvas) & Status Bar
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
    let mut canvas_st =
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_COMMAND | CAP_SCROLL | CAP_SET_VALUE | CAP_INVOKE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        CANVAS_RECT,
        "Diagram Visual Canvas",
        &canvas_val,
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

fn parse_toggle_arg(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!current)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_color_arg(arg: &str) -> Option<usize> {
    let s = arg.trim();
    if let Ok(idx) = s.parse::<usize>() {
        return (idx < ACCENT_PALETTE.len()).then_some(idx);
    }
    ACCENT_PALETTE
        .iter()
        .position(|a| a.name.eq_ignore_ascii_case(s))
}

fn parse_shape_strict(arg: &str) -> Option<NodeShape> {
    let s = arg.trim();
    if verb_eq(s, "rect") || verb_eq(s, "box") || verb_eq(s, "rectangle") {
        Some(NodeShape::Rect)
    } else if verb_eq(s, "rounded") || verb_eq(s, "round") {
        Some(NodeShape::Rounded)
    } else if verb_eq(s, "diamond") || verb_eq(s, "decision") {
        Some(NodeShape::Diamond)
    } else if verb_eq(s, "cylinder") || verb_eq(s, "db") || verb_eq(s, "database") {
        Some(NodeShape::Cylinder)
    } else if verb_eq(s, "stadium") || verb_eq(s, "pill") || verb_eq(s, "oval") {
        Some(NodeShape::Stadium)
    } else {
        None
    }
}

fn adjust_node_slider(doc: &mut ChartDocument, raw: &str) -> SemanticOutcome {
    if doc.nodes.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur = doc.selected_node_1based_index() as i32;
    let max = doc.nodes.len() as i32;
    let Some(next) = parse_adjust_delta(raw, cur, 1, 1, max) else {
        return SemanticOutcome::Unsupported;
    };
    if doc.select_node_by_1based_index(next as usize) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Execute a Semantic Control v3 command string against ChartCraft state.
pub fn execute_command(
    doc: &mut ChartDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.empty", "chartcraft", "empty command");
        return SemanticOutcome::Unsupported;
    }

    // Direct Mermaid snippet paste works on both NID_APP_CTL and NID_CANVAS!
    if trimmed.starts_with("flowchart ")
        || trimmed.starts_with("graph ")
        || trimmed.starts_with("sequenceDiagram")
        || trimmed.starts_with("erDiagram")
        || trimmed.contains("-->")
    {
        doc.mermaid_text = String::from(trimmed);
        return match doc.apply_mermaid_text() {
            Ok(()) => {
                doc.sem_log.log_cmd(
                    now_ms(),
                    LogActor::Agent,
                    0,
                    "mermaid.set",
                    "mermaid",
                    &format!("{}N {}E", doc.nodes.len(), doc.edges.len()),
                );
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Mermaid parse error: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    let (verb, args) = parse_command_line(trimmed);

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        doc.status = format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", "));
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "help", "chartcraft", "listed commands");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: chartcraft v{} | {} cmds | {}B",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "schema",
            "chartcraft",
            &format!("{} cmds {}B", COMMANDS.len(), js.len()),
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let summary = format!(
            "{} {} | {}N {}E | {} | Snap:{}",
            doc.mode.full_name(),
            doc.layout_dir.code(),
            doc.nodes.len(),
            doc.edges.len(),
            if doc.orthogonal { "Ortho" } else { "Direct" },
            if doc.snap_to_grid { "16px" } else { "Off" }
        );
        doc.status = summary.clone();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "status", "chartcraft", &summary);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "preset") {
        let (tok, _) = parse_command_line(args);
        let mode = if tok == "0" || verb_eq(tok, "flowchart") || verb_eq(tok, "flow") {
            DiagramMode::Flowchart
        } else if tok == "1" || verb_eq(tok, "sequence") || verb_eq(tok, "seq") {
            DiagramMode::Sequence
        } else if tok == "2" || verb_eq(tok, "erd") {
            DiagramMode::Erd
        } else if tok == "3" || verb_eq(tok, "architecture") || verb_eq(tok, "arch") {
            DiagramMode::Architecture
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "preset", tok, "unknown preset");
            return SemanticOutcome::Unsupported;
        };
        doc.load_preset(mode);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "preset", mode.full_name(), "loaded");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "new") {
        doc.new_minimal_diagram();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "new", "chartcraft", "2N 1E");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "layout") {
        let (tok, _) = parse_command_line(args);
        let dir = if verb_eq(tok, "lr") {
            LayoutDir::Lr
        } else if verb_eq(tok, "td") || verb_eq(tok, "tb") {
            LayoutDir::Td
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "layout", tok, "expected lr|td");
            return SemanticOutcome::Unsupported;
        };
        doc.apply_auto_layout(dir);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "layout", dir.code(), "applied");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ortho") {
        let Some(next) = parse_toggle_arg(args, doc.orthogonal) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.orthogonal {
            doc.toggle_orthogonal();
        }
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "ortho",
            "routing",
            if doc.orthogonal { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "snap") {
        let Some(next) = parse_toggle_arg(args, doc.snap_to_grid) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.snap_to_grid {
            doc.toggle_snap();
        }
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "snap",
            "grid",
            if doc.snap_to_grid { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let Some(next) = parse_toggle_arg(args, doc.show_grid) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.show_grid {
            doc.toggle_grid();
        }
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "grid",
            "canvas",
            if doc.show_grid { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "connect.mode") {
        let Some(next) = parse_toggle_arg(args, doc.connect_mode) else {
            return SemanticOutcome::Unsupported;
        };
        if next != doc.connect_mode {
            doc.toggle_connect_mode();
        }
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "connect.mode",
            "canvas",
            if doc.connect_mode { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "node.add") {
        let shape = match parse_kv_arg(args, "shape") {
            Some(s) => match parse_shape_strict(s) {
                Some(sh) => Some(sh),
                None => return SemanticOutcome::Unsupported,
            },
            None => None,
        };
        let label = parse_kv_arg(args, "label").or_else(|| {
            if !args.trim().is_empty() && !args.contains('=') {
                Some(unquote(args))
            } else {
                None
            }
        });
        return if let Some(id) = doc.add_node(shape, label) {
            doc.sem_log.log_cmd(
                now_ms(),
                LogActor::Agent,
                0,
                "node.add",
                &format!("N{id}"),
                label.unwrap_or("Step"),
            );
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "node.select") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "prev") {
            doc.select_prev_node();
        } else if verb_eq(tok, "next") {
            doc.select_next_node();
        } else if !tok.is_empty() {
            let found = doc
                .nodes
                .iter()
                .find(|n| n.code_id.eq_ignore_ascii_case(tok) || format!("{}", n.id) == tok)
                .map(|n| n.id);
            if let Some(id) = found {
                doc.selected_node = Some(id);
                doc.ensure_valid_connect_target();
                doc.status = format!("Selected {tok}");
            } else {
                return SemanticOutcome::Unsupported;
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "node.select", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "node.label") {
        let text = unquote(args);
        if text.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        return if doc.set_selected_node_label(text) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "node.label", "node", text);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "node.shape") {
        let Some(sh) = parse_shape_strict(args) else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.set_selected_node_shape(sh) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "node.shape", sh.full_name(), "ok");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "node.color") {
        let Some(ci) = parse_color_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.set_selected_node_color(ci) {
            doc.sem_log.log_cmd(
                now_ms(),
                LogActor::Agent,
                0,
                "node.color",
                ACCENT_PALETTE[ci].name,
                "ok",
            );
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "node.move") {
        let dx_s = parse_kv_arg(args, "dx");
        let dy_s = parse_kv_arg(args, "dy");
        if dx_s.is_some() || dy_s.is_some() {
            let dx = match dx_s {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            let dy = match dy_s {
                Some(v) => match v.parse::<i32>() {
                    Ok(n) => n,
                    Err(_) => return SemanticOutcome::Unsupported,
                },
                None => 0,
            };
            return if doc.nudge_selected_node(dx, dy) {
                doc.sem_log.log_cmd(
                    now_ms(),
                    LogActor::Agent,
                    0,
                    "node.move",
                    "nudge",
                    &format!("dx={dx} dy={dy}"),
                );
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            };
        }
        let Some(x) = parse_kv_arg(args, "x").and_then(|v| v.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(y) = parse_kv_arg(args, "y").and_then(|v| v.parse::<i32>().ok()) else {
            return SemanticOutcome::Unsupported;
        };
        let target_id = parse_kv_arg(args, "id")
            .map(String::from)
            .or_else(|| doc.selected_node_ref().map(|n| n.code_id.clone()));
        let Some(tid) = target_id else {
            return SemanticOutcome::Unsupported;
        };
        let cmd = format!("move {tid} {x} {y}");
        return match doc.exec_canvas_command(&cmd) {
            Ok(()) => {
                doc.sem_log
                    .log_cmd(now_ms(), LogActor::Agent, 0, "node.move", &tid, &format!("({x},{y})"));
                SemanticOutcome::Ok
            }
            Err(_) => SemanticOutcome::Unsupported,
        };
    }

    if verb_eq(verb, "node.dup") {
        return if let Some(id) = doc.duplicate_selected_node() {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "node.dup", &format!("N{id}"), "ok");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "node.del") {
        return if doc.delete_selected_node() {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "node.del", "node", "deleted");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "edge.connect") {
        if let (Some(f), Some(t)) = (parse_kv_arg(args, "from"), parse_kv_arg(args, "to")) {
            let lbl = parse_kv_arg(args, "label").unwrap_or("flow");
            let cmd = format!("connect {f} {t} {lbl}");
            return match doc.exec_canvas_command(&cmd) {
                Ok(()) => {
                    doc.sem_log
                        .log_cmd(now_ms(), LogActor::Agent, 0, "edge.connect", &format!("{f}->{t}"), lbl);
                    SemanticOutcome::Ok
                }
                Err(_) => SemanticOutcome::Unsupported,
            };
        }
        let lbl = parse_kv_arg(args, "label");
        return if doc.connect_selected_to_target(lbl).is_some() {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "edge.connect", "target", lbl.unwrap_or("flow"));
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "edge.select") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "prev") {
            doc.select_prev_edge();
        } else if verb_eq(tok, "next") {
            doc.select_next_edge();
        } else if let Ok(idx) = tok.parse::<usize>() {
            let Some(e) = doc.edges.get(idx) else {
                return SemanticOutcome::Unsupported;
            };
            doc.selected_edge = Some(e.id);
            doc.status = format!("Selected Edge #{} ({})", e.id, e.label);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "edge.select", tok, "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "edge.label") {
        let text = unquote(args);
        return if doc.set_selected_edge_label(text) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "edge.label", "edge", text);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "edge.reverse") {
        return if doc.reverse_selected_edge() {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "edge.reverse", "edge", "ok");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "edge.dashed") {
        let Some(cur) = doc.selected_edge_ref().map(|e| e.dashed) else {
            return SemanticOutcome::Unsupported;
        };
        let Some(next) = parse_toggle_arg(args, cur) else {
            return SemanticOutcome::Unsupported;
        };
        if next != cur {
            doc.toggle_selected_edge_dashed();
        }
        doc.sem_log.log_cmd(
            now_ms(),
            LogActor::Agent,
            0,
            "edge.dashed",
            "edge",
            if next { "dashed" } else { "solid" },
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "edge.del") {
        return if doc.delete_selected_edge() {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "edge.del", "edge", "deleted");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "mermaid.set") {
        let src = args.trim();
        if src.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        // Support literal `\n` escapes in single-line commands!
        let decoded = src.replace("\\n", "\n");
        doc.mermaid_text = decoded;
        doc.mermaid_scroll = 0;
        return match doc.apply_mermaid_text() {
            Ok(()) => {
                doc.sem_log.log_cmd(
                    now_ms(),
                    LogActor::Agent,
                    0,
                    "mermaid.set",
                    "mermaid",
                    &format!("{}N {}E", doc.nodes.len(), doc.edges.len()),
                );
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.mermaid_dirty = true;
                doc.status = format!("Mermaid parse error: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "mermaid.sync") {
        doc.sync_mermaid_from_graph();
        doc.status = String::from("Synced Mermaid code from canvas");
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "mermaid.sync", "mermaid", "synced");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mermaid.demo") {
        doc.load_next_demo_mermaid();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "mermaid.demo", "mermaid", "loaded");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "mermaid.scroll") {
        return if doc.scroll_mermaid_arg(args) {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, "mermaid.scroll", "mermaid", args.trim());
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "undo") {
        doc.undo();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "undo", "chartcraft", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        doc.redo();
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "redo", "chartcraft", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Path set -> {}", doc.file_path);
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, "path", p, "set");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        return match doc.save_project_to_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "load") {
        let p = parse_kv_arg(args, "path").unwrap_or(args).trim();
        if !p.is_empty() {
            doc.file_path = String::from(p);
        }
        return match doc.load_project_from_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "load.mmd") {
        return match doc.load_mmd_from_fs(fs) {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Load .mmd failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    if verb_eq(verb, "export") {
        let (tok, _) = parse_command_line(args);
        let res = if verb_eq(tok, "svg") {
            doc.export_svg_to_fs(fs)
        } else if verb_eq(tok, "png") {
            doc.export_png_to_fs(fs)
        } else if verb_eq(tok, "pdf") {
            doc.export_pdf_to_fs(fs)
        } else if verb_eq(tok, "mmd") || verb_eq(tok, "mermaid") {
            doc.export_mmd_to_fs(fs)
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "export", tok, "unknown format");
            return SemanticOutcome::Unsupported;
        };
        return match res {
            Ok(_) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }

    // Fallback to legacy concise canvas commands (`add`, `move`, `select`, `connect`)
    match doc.exec_canvas_command(trimmed) {
        Ok(()) => {
            doc.sem_log
                .log_cmd(now_ms(), LogActor::Agent, 0, verb, "canvas", &doc.status.clone());
            SemanticOutcome::Ok
        }
        Err(e) => {
            doc.status = format!("Command error: {e}");
            doc.sem_log.log_error(now_ms(), NID_APP_CTL, verb, trimmed, &e);
            SemanticOutcome::Unsupported
        }
    }
}

/// Dispatch an incoming Semantic Control v3 `OP_SEMANTIC_ACT` directly against `ChartDocument`
/// and `FsBackend`, handling ALL 8 `SemanticAction` variants + `SetValue` fallback on `NID_APP_CTL`.
pub fn handle_semantic_act(
    doc: &mut ChartDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => {
                if doc.scroll_mermaid_arg(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(delta) => adjust_node_slider(doc, delta),
            SemanticAction::Invoke => execute_command(doc, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        },

        id if (NID_PRESET_BASE..NID_PRESET_BASE + 4).contains(&id)
            && (is_click || matches!(action, SemanticAction::Focus)) =>
        {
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

        NID_MERMAID_SCROLL => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_mermaid_arg(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::MermaidCode;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if doc.scroll_mermaid_arg(dir) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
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
        NID_NODE_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                adjust_node_slider(doc, arg)
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_CANVAS => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Command(val) | SemanticAction::SetValue(val) => {
                execute_command(doc, fs, val)
            }
            SemanticAction::Scroll(dir) => {
                let s = dir.trim();
                if verb_eq(s, "left") {
                    doc.nudge_selected_node(-1, 0);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "right") {
                    doc.nudge_selected_node(1, 0);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "up") {
                    doc.nudge_selected_node(0, -1);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "down") {
                    doc.nudge_selected_node(0, 1);
                    SemanticOutcome::Ok
                } else if doc.scroll_mermaid_arg(s) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(delta) => adjust_node_slider(doc, delta),
            SemanticAction::Invoke => {
                doc.select_next_node();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        NID_STATUS | NID_NODE_PANEL | NID_EDGE_PANEL => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
