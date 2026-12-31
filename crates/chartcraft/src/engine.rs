//! ChartCraft — Pure-integer document state machine:
//! 4 presets, node/edge editing, drag with 16px Snap-to-Grid, connect mode,
//! bidirectional Mermaid sync/parse, 24-level Undo/Redo, and industry file I/O.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{
    parse_adjust_delta, verb_eq, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
};
use studio_io::{parent_dir, FsBackend};

#[inline]
pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        0
    }
}

use crate::export::{
    parse_project_json, render_pdf, render_png, render_svg, serialize_project_json, ProjectData,
};
use crate::layout::auto_layout_graph;
use crate::mermaid::{parse_mermaid, serialize_mermaid};
use crate::model::{
    compute_edge_route, point_hits_edge, point_in_node, recommended_node_width, snap_coord,
    DiagramEdge, DiagramMode, DiagramNode, DragState, FocusField, LayoutDir, NodeShape, Snapshot,
    ACCENT_PALETTE, CANVAS_WORLD_H, CANVAS_WORLD_W, GRID_STEP, MAX_EDGES_GRAPH, MAX_NODES_GRAPH,
    MAX_UNDO,
};
use crate::presets::{build_preset, MERMAID_DEMO_SNIPPETS};

pub struct ChartDocument {
    pub mode: DiagramMode,
    pub title: String,
    pub layout_dir: LayoutDir,
    pub orthogonal: bool,
    pub snap_to_grid: bool,
    pub show_grid: bool,
    pub nodes: Vec<DiagramNode>,
    pub edges: Vec<DiagramEdge>,
    pub selected_node: Option<u32>,
    pub selected_edge: Option<u32>,
    pub connect_mode: bool,
    pub connect_target_idx: usize,
    pub mermaid_text: String,
    pub mermaid_scroll: usize,
    pub mermaid_dirty: bool,
    pub demo_idx: usize,
    pub file_path: String,
    pub focus: FocusField,
    pub drag: Option<DragState>,
    pub next_node_id: u32,
    pub next_edge_id: u32,
    pub undo_stack: Vec<Snapshot>,
    pub redo_stack: Vec<Snapshot>,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl ChartDocument {
    pub fn new() -> Self {
        let preset = build_preset(DiagramMode::Flowchart);
        let next_node_id = preset.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        let next_edge_id = preset.edges.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        let mmd = serialize_mermaid(preset.mode, preset.layout_dir, &preset.nodes, &preset.edges);
        let mut sem_log = SemanticLogger::new("chartcraft");
        sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "chartcraft",
            &format!("mode=flowchart nodes={} edges={}", preset.nodes.len(), preset.edges.len()),
        );
        let mut doc = Self {
            mode: preset.mode,
            title: preset.title,
            layout_dir: preset.layout_dir,
            orthogonal: preset.orthogonal,
            snap_to_grid: true,
            show_grid: true,
            nodes: preset.nodes,
            edges: preset.edges,
            selected_node: preset.selected_node,
            selected_edge: preset.selected_edge,
            connect_mode: false,
            connect_target_idx: 2,
            mermaid_text: mmd,
            mermaid_scroll: 0,
            mermaid_dirty: false,
            demo_idx: 0,
            file_path: String::from("/home/diagram.chart.json"),
            focus: FocusField::None,
            drag: None,
            next_node_id,
            next_edge_id,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            status: String::from("Loaded FreeModOS AI Agent Architecture (7 nodes, 7 edges)"),
            sem_log,
        };
        doc.ensure_valid_connect_target();
        doc
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            mode: self.mode,
            title: self.title.clone(),
            layout_dir: self.layout_dir,
            orthogonal: self.orthogonal,
            nodes: self.nodes.clone(),
            edges: self.edges.clone(),
            selected_node: self.selected_node,
            selected_edge: self.selected_edge,
            next_node_id: self.next_node_id,
            next_edge_id: self.next_edge_id,
        }
    }

    pub fn push_undo(&mut self) {
        let snap = self.snapshot();
        self.undo_stack.push(snap);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn apply_snapshot(&mut self, snap: Snapshot) {
        self.mode = snap.mode;
        self.title = snap.title;
        self.layout_dir = snap.layout_dir;
        self.orthogonal = snap.orthogonal;
        self.nodes = snap.nodes;
        self.edges = snap.edges;
        self.selected_node = snap.selected_node;
        self.selected_edge = snap.selected_edge;
        self.next_node_id = snap.next_node_id;
        self.next_edge_id = snap.next_edge_id;
        self.connect_mode = false;
        self.drag = None;
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        self.redo_stack.push(cur);
        if self.redo_stack.len() > MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.apply_snapshot(prev);
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        self.undo_stack.push(cur);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.apply_snapshot(next);
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    pub fn sync_mermaid_from_graph(&mut self) {
        self.mermaid_text = serialize_mermaid(self.mode, self.layout_dir, &self.nodes, &self.edges);
        self.mermaid_dirty = false;
        let line_cnt = self.mermaid_text.lines().count();
        if self.mermaid_scroll >= line_cnt {
            self.mermaid_scroll = line_cnt.saturating_sub(1);
        }
    }

    pub fn selected_node_ref(&self) -> Option<&DiagramNode> {
        let id = self.selected_node?;
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn selected_edge_ref(&self) -> Option<&DiagramEdge> {
        let id = self.selected_edge?;
        self.edges.iter().find(|e| e.id == id)
    }

    pub fn node_by_id(&self, id: u32) -> Option<&DiagramNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn ensure_valid_connect_target(&mut self) {
        if self.nodes.is_empty() {
            self.connect_target_idx = 0;
            return;
        }
        if self.connect_target_idx >= self.nodes.len() {
            self.connect_target_idx = 0;
        }
        if let Some(sel) = self.selected_node {
            if self.nodes.len() > 1 && self.nodes[self.connect_target_idx].id == sel {
                self.connect_target_idx = (self.connect_target_idx + 1) % self.nodes.len();
            }
        }
    }

    pub fn connect_target_node(&self) -> Option<&DiagramNode> {
        self.nodes.get(self.connect_target_idx)
    }

    pub fn load_preset(&mut self, mode: DiagramMode) {
        self.push_undo();
        let preset = build_preset(mode);
        self.mode = preset.mode;
        self.title = preset.title;
        self.layout_dir = preset.layout_dir;
        self.orthogonal = preset.orthogonal;
        self.nodes = preset.nodes;
        self.edges = preset.edges;
        self.selected_node = preset.selected_node;
        self.selected_edge = preset.selected_edge;
        self.next_node_id = self.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        self.next_edge_id = self.edges.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.connect_mode = false;
        self.drag = None;
        self.focus = FocusField::None;
        self.mermaid_scroll = 0;
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = format!(
            "Preset: {} ({} nodes, {} edges)",
            self.title,
            self.nodes.len(),
            self.edges.len()
        );
    }

    pub fn new_minimal_diagram(&mut self) {
        self.push_undo();
        self.mode = DiagramMode::Flowchart;
        self.title = String::from("New Flowchart");
        self.layout_dir = LayoutDir::Lr;
        self.orthogonal = true;
        self.nodes = vec![
            DiagramNode {
                id: 1,
                code_id: String::from("A"),
                label: String::from("Start"),
                shape: NodeShape::Stadium,
                color_idx: 0,
                x: 96,
                y: 144,
                w: 104,
                h: 42,
            },
            DiagramNode {
                id: 2,
                code_id: String::from("B"),
                label: String::from("Process"),
                shape: NodeShape::Rounded,
                color_idx: 1,
                x: 288,
                y: 144,
                w: 112,
                h: 46,
            },
        ];
        self.edges = vec![DiagramEdge {
            id: 1,
            from: 1,
            to: 2,
            label: String::from("next"),
            dashed: false,
            erd_rel: String::new(),
        }];
        self.selected_node = Some(1);
        self.selected_edge = Some(1);
        self.next_node_id = 3;
        self.next_edge_id = 2;
        self.connect_mode = false;
        self.drag = None;
        self.focus = FocusField::None;
        self.mermaid_scroll = 0;
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = String::from("Created fresh 2-node diagram");
    }

    pub fn apply_auto_layout(&mut self, dir: LayoutDir) {
        self.push_undo();
        self.layout_dir = dir;
        auto_layout_graph(&mut self.nodes, &self.edges, dir, self.snap_to_grid);
        self.sync_mermaid_from_graph();
        self.status = format!("Auto-Layout {} applied ({} nodes)", dir.code(), self.nodes.len());
    }

    pub fn toggle_orthogonal(&mut self) {
        self.push_undo();
        self.orthogonal = !self.orthogonal;
        self.status = format!(
            "Arrow routing: {}",
            if self.orthogonal { "Orthogonal" } else { "Direct" }
        );
    }

    pub fn toggle_snap(&mut self) {
        self.snap_to_grid = !self.snap_to_grid;
        self.status = format!(
            "Snap-to-Grid (16px): {}",
            if self.snap_to_grid { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_grid(&mut self) {
        self.show_grid = !self.show_grid;
        self.status = format!(
            "Dot Grid: {}",
            if self.show_grid { "Visible" } else { "Hidden" }
        );
    }

    pub fn toggle_connect_mode(&mut self) {
        if self.nodes.len() < 2 {
            self.connect_mode = false;
            self.status = String::from("Need at least 2 nodes to connect");
            return;
        }
        if self.selected_node.is_none() {
            self.selected_node = self.nodes.first().map(|n| n.id);
        }
        self.connect_mode = !self.connect_mode;
        self.status = if self.connect_mode {
            String::from("Connect Mode ON: click a target node on canvas")
        } else {
            String::from("Connect Mode OFF")
        };
    }

    pub fn select_prev_node(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let idx = self
            .selected_node
            .and_then(|id| self.nodes.iter().position(|n| n.id == id))
            .unwrap_or(0);
        let next_idx = if idx == 0 {
            self.nodes.len() - 1
        } else {
            idx - 1
        };
        let node = &self.nodes[next_idx];
        self.selected_node = Some(node.id);
        self.status = format!("Selected {} ({})", node.code_id, node.label);
        self.ensure_valid_connect_target();
    }

    pub fn select_next_node(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let idx = self
            .selected_node
            .and_then(|id| self.nodes.iter().position(|n| n.id == id))
            .unwrap_or(0);
        let next_idx = (idx + 1) % self.nodes.len();
        let node = &self.nodes[next_idx];
        self.selected_node = Some(node.id);
        self.status = format!("Selected {} ({})", node.code_id, node.label);
        self.ensure_valid_connect_target();
    }

    pub fn select_node_by_1based_index(&mut self, one_based: usize) -> bool {
        if self.nodes.is_empty() || one_based == 0 || one_based > self.nodes.len() {
            return false;
        }
        let node = &self.nodes[one_based - 1];
        self.selected_node = Some(node.id);
        self.status = format!("Selected {} ({})", node.code_id, node.label);
        self.ensure_valid_connect_target();
        true
    }

    pub fn selected_node_1based_index(&self) -> usize {
        self.selected_node
            .and_then(|id| self.nodes.iter().position(|n| n.id == id))
            .map(|i| i + 1)
            .unwrap_or(if self.nodes.is_empty() { 0 } else { 1 })
    }

    pub fn scroll_mermaid_arg(&mut self, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        let line_cnt = self.mermaid_text.lines().count();
        let max_scroll = line_cnt.saturating_sub(1);
        if verb_eq(s, "up") {
            self.mermaid_scroll = self.mermaid_scroll.saturating_sub(1);
        } else if verb_eq(s, "down") {
            self.mermaid_scroll = (self.mermaid_scroll + 1).min(max_scroll);
        } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
            self.mermaid_scroll = self.mermaid_scroll.saturating_sub(5);
        } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
            self.mermaid_scroll = (self.mermaid_scroll + 5).min(max_scroll);
        } else if verb_eq(s, "top") || verb_eq(s, "home") {
            self.mermaid_scroll = 0;
        } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
            self.mermaid_scroll = max_scroll;
        } else if let Some(v) = parse_adjust_delta(s, self.mermaid_scroll as i32, 1, 0, max_scroll as i32) {
            self.mermaid_scroll = v.max(0) as usize;
        } else {
            return false;
        }
        self.status = format!("Mermaid scroll line {}/{}", self.mermaid_scroll + 1, line_cnt.max(1));
        true
    }

    pub fn select_prev_edge(&mut self) {
        if self.edges.is_empty() {
            return;
        }
        let idx = self
            .selected_edge
            .and_then(|id| self.edges.iter().position(|e| e.id == id))
            .unwrap_or(0);
        let prev_idx = if idx == 0 {
            self.edges.len() - 1
        } else {
            idx - 1
        };
        let e = &self.edges[prev_idx];
        self.selected_edge = Some(e.id);
        self.status = format!("Selected Edge #{} ({})", e.id, e.label);
    }

    pub fn select_next_edge(&mut self) {
        if self.edges.is_empty() {
            return;
        }
        let idx = self
            .selected_edge
            .and_then(|id| self.edges.iter().position(|e| e.id == id))
            .unwrap_or(0);
        let next_idx = (idx + 1) % self.edges.len();
        let e = &self.edges[next_idx];
        self.selected_edge = Some(e.id);
        self.status = format!("Selected Edge #{} ({})", e.id, e.label);
    }

    pub fn cycle_connect_target(&mut self) {
        if self.nodes.len() < 2 {
            return;
        }
        let len = self.nodes.len();
        for _ in 0..len {
            self.connect_target_idx = (self.connect_target_idx + 1) % len;
            if Some(self.nodes[self.connect_target_idx].id) != self.selected_node {
                break;
            }
        }
        let t = &self.nodes[self.connect_target_idx];
        self.status = format!("Link target -> {} ({})", t.code_id, t.label);
    }

    pub fn add_node(&mut self, shape_opt: Option<NodeShape>, label_opt: Option<&str>) -> Option<u32> {
        if self.nodes.len() >= MAX_NODES_GRAPH {
            self.status = String::from("Node limit reached (48)");
            return None;
        }
        self.push_undo();
        let id = self.next_node_id;
        self.next_node_id += 1;
        let code_id = format!("N{id}");
        let shape = shape_opt.unwrap_or(NodeShape::Rounded);
        let label = match label_opt {
            Some(s) if !s.trim().is_empty() => String::from(s.trim()),
            _ => format!("Step {id}"),
        };
        let w = recommended_node_width(&label, shape);
        let h = shape.default_height();
        let color_idx = (id as usize) % ACCENT_PALETTE.len();

        // Place near selected node or cascade cleanly inside canvas
        let (base_x, base_y) = if let Some(sel) = self.selected_node_ref() {
            (sel.x + 32, sel.y + 48)
        } else {
            (48 + ((id as i32 * 32) % 320), 64 + ((id as i32 * 24) % 180))
        };
        let mut nx = base_x.clamp(16, CANVAS_WORLD_W - w - 16);
        let mut ny = base_y.clamp(34, CANVAS_WORLD_H - h - 14);
        if self.snap_to_grid {
            nx = snap_coord(nx, GRID_STEP).clamp(16, CANVAS_WORLD_W - w - 16);
            ny = snap_coord(ny, GRID_STEP).clamp(32, CANVAS_WORLD_H - h - 14);
        }

        self.nodes.push(DiagramNode {
            id,
            code_id: code_id.clone(),
            label: label.clone(),
            shape,
            color_idx,
            x: nx,
            y: ny,
            w,
            h,
        });
        self.selected_node = Some(id);
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = format!("Added node {code_id} ({label})");
        Some(id)
    }

    pub fn duplicate_selected_node(&mut self) -> Option<u32> {
        let src = self.selected_node_ref()?.clone();
        if self.nodes.len() >= MAX_NODES_GRAPH {
            return None;
        }
        self.push_undo();
        let id = self.next_node_id;
        self.next_node_id += 1;
        let code_id = format!("N{id}");
        let mut nx = (src.x + 32).clamp(16, CANVAS_WORLD_W - src.w - 16);
        let mut ny = (src.y + 32).clamp(32, CANVAS_WORLD_H - src.h - 14);
        if self.snap_to_grid {
            nx = snap_coord(nx, GRID_STEP).clamp(16, CANVAS_WORLD_W - src.w - 16);
            ny = snap_coord(ny, GRID_STEP).clamp(32, CANVAS_WORLD_H - src.h - 14);
        }
        self.nodes.push(DiagramNode {
            id,
            code_id: code_id.clone(),
            label: src.label,
            shape: src.shape,
            color_idx: src.color_idx,
            x: nx,
            y: ny,
            w: src.w,
            h: src.h,
        });
        self.selected_node = Some(id);
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = format!("Duplicated node -> {code_id}");
        Some(id)
    }

    pub fn delete_selected_node(&mut self) -> bool {
        let Some(del_id) = self.selected_node else {
            return false;
        };
        if self.nodes.len() <= 1 {
            self.status = String::from("Cannot delete last remaining node");
            return false;
        }
        self.push_undo();
        self.nodes.retain(|n| n.id != del_id);
        self.edges.retain(|e| e.from != del_id && e.to != del_id);
        self.selected_node = self.nodes.first().map(|n| n.id);
        if let Some(eid) = self.selected_edge {
            if !self.edges.iter().any(|e| e.id == eid) {
                self.selected_edge = self.edges.first().map(|e| e.id);
            }
        }
        self.connect_mode = false;
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = format!("Deleted node #{del_id} ({} nodes left)", self.nodes.len());
        true
    }

    pub fn connect_nodes(&mut self, from_id: u32, to_id: u32, label: &str) -> Option<u32> {
        if self.edges.len() >= MAX_EDGES_GRAPH {
            self.status = String::from("Edge limit reached (96)");
            return None;
        }
        if !self.nodes.iter().any(|n| n.id == from_id) || !self.nodes.iter().any(|n| n.id == to_id) {
            return None;
        }
        self.push_undo();
        let eid = self.next_edge_id;
        self.next_edge_id += 1;
        let erd_rel = if self.mode == DiagramMode::Erd {
            String::from("||--o{")
        } else {
            String::new()
        };
        self.edges.push(DiagramEdge {
            id: eid,
            from: from_id,
            to: to_id,
            label: String::from(label.trim()),
            dashed: false,
            erd_rel,
        });
        self.selected_edge = Some(eid);
        self.connect_mode = false;
        self.sync_mermaid_from_graph();
        let fc = self.node_by_id(from_id).map(|n| n.code_id.as_str()).unwrap_or("?");
        let tc = self.node_by_id(to_id).map(|n| n.code_id.as_str()).unwrap_or("?");
        self.status = format!("Connected {fc} -> {tc}");
        Some(eid)
    }

    pub fn connect_selected_to_target(&mut self, custom_label: Option<&str>) -> Option<u32> {
        let from_id = self.selected_node?;
        self.ensure_valid_connect_target();
        let to_id = self.connect_target_node()?.id;
        if from_id == to_id {
            return None;
        }
        let lbl = custom_label.unwrap_or("flow");
        self.connect_nodes(from_id, to_id, lbl)
    }

    pub fn delete_selected_edge(&mut self) -> bool {
        let Some(eid) = self.selected_edge else {
            return false;
        };
        if !self.edges.iter().any(|e| e.id == eid) {
            return false;
        }
        self.push_undo();
        self.edges.retain(|e| e.id != eid);
        self.selected_edge = self.edges.first().map(|e| e.id);
        self.sync_mermaid_from_graph();
        self.status = format!("Deleted edge #{eid} ({} edges left)", self.edges.len());
        true
    }

    pub fn reverse_selected_edge(&mut self) -> bool {
        let Some(eid) = self.selected_edge else {
            return false;
        };
        if !self.edges.iter().any(|e| e.id == eid) {
            return false;
        }
        self.push_undo();
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == eid) {
            core::mem::swap(&mut e.from, &mut e.to);
        }
        self.sync_mermaid_from_graph();
        self.status = format!("Reversed edge #{eid}");
        true
    }

    pub fn toggle_selected_edge_dashed(&mut self) -> bool {
        let Some(eid) = self.selected_edge else {
            return false;
        };
        if !self.edges.iter().any(|e| e.id == eid) {
            return false;
        }
        self.push_undo();
        let mut is_dashed = false;
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == eid) {
            e.dashed = !e.dashed;
            is_dashed = e.dashed;
        }
        self.sync_mermaid_from_graph();
        self.status = format!(
            "Edge #{eid}: {}",
            if is_dashed { "Dashed" } else { "Solid" }
        );
        true
    }

    pub fn set_selected_node_shape(&mut self, shape: NodeShape) -> bool {
        let Some(id) = self.selected_node else {
            return false;
        };
        if !self.nodes.iter().any(|n| n.id == id) {
            return false;
        }
        self.push_undo();
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.shape = shape;
            n.h = shape.default_height();
            n.w = recommended_node_width(&n.label, shape).max(n.w);
            n.x = n.x.clamp(8, CANVAS_WORLD_W - n.w - 8);
            n.y = n.y.clamp(30, CANVAS_WORLD_H - n.h - 8);
        }
        self.sync_mermaid_from_graph();
        self.status = format!("Node shape -> {}", shape.full_name());
        true
    }

    pub fn set_selected_node_color(&mut self, color_idx: usize) -> bool {
        let Some(id) = self.selected_node else {
            return false;
        };
        let ci = color_idx % ACCENT_PALETTE.len();
        if !self.nodes.iter().any(|n| n.id == id) {
            return false;
        }
        self.push_undo();
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.color_idx = ci;
        }
        self.status = format!("Node accent -> {}", ACCENT_PALETTE[ci].name);
        true
    }

    pub fn set_selected_node_label(&mut self, new_label: &str) -> bool {
        let Some(id) = self.selected_node else {
            return false;
        };
        let clean: String = new_label
            .chars()
            .filter(|&ch| ch != '\n' && ch != '\r')
            .take(36)
            .collect();
        self.push_undo();
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.label = clean;
            n.w = recommended_node_width(&n.label, n.shape);
            n.x = n.x.clamp(8, CANVAS_WORLD_W - n.w - 8);
        }
        self.sync_mermaid_from_graph();
        self.status = String::from("Updated node label");
        true
    }

    pub fn edit_selected_node_label_live(&mut self, new_label: String) {
        let Some(id) = self.selected_node else {
            return;
        };
        let clean: String = new_label
            .chars()
            .filter(|&ch| ch != '\n' && ch != '\r')
            .take(36)
            .collect();
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            n.label = clean;
            n.w = recommended_node_width(&n.label, n.shape);
            n.x = n.x.clamp(8, CANVAS_WORLD_W - n.w - 8);
        }
        self.sync_mermaid_from_graph();
    }

    pub fn set_selected_edge_label(&mut self, new_label: &str) -> bool {
        let Some(eid) = self.selected_edge else {
            return false;
        };
        let clean: String = new_label
            .chars()
            .filter(|&ch| ch != '\n' && ch != '\r')
            .take(28)
            .collect();
        self.push_undo();
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == eid) {
            e.label = clean;
        }
        self.sync_mermaid_from_graph();
        self.status = String::from("Updated edge label");
        true
    }

    pub fn edit_selected_edge_label_live(&mut self, new_label: String) {
        let Some(eid) = self.selected_edge else {
            return;
        };
        let clean: String = new_label
            .chars()
            .filter(|&ch| ch != '\n' && ch != '\r')
            .take(28)
            .collect();
        if let Some(e) = self.edges.iter_mut().find(|e| e.id == eid) {
            e.label = clean;
        }
        self.sync_mermaid_from_graph();
    }

    pub fn nudge_selected_node(&mut self, dx: i32, dy: i32) -> bool {
        let Some(id) = self.selected_node else {
            return false;
        };
        let step = if self.snap_to_grid { GRID_STEP } else { 8 };
        self.push_undo();
        if let Some(n) = self.nodes.iter_mut().find(|n| n.id == id) {
            let mut nx = n.x + dx * step;
            let mut ny = n.y + dy * step;
            if self.snap_to_grid {
                nx = snap_coord(nx, GRID_STEP);
                ny = snap_coord(ny, GRID_STEP);
            }
            n.x = nx.clamp(8, CANVAS_WORLD_W - n.w - 8);
            n.y = ny.clamp(30, CANVAS_WORLD_H - n.h - 8);
            self.status = format!("Moved {} to ({}, {})", n.code_id, n.x, n.y);
            return true;
        }
        false
    }

    // ========================================================================
    // Canvas Pointer Hit-Testing & Node Dragging
    // ========================================================================

    pub fn hit_node_at(&self, cx: i32, cy: i32) -> Option<u32> {
        for n in self.nodes.iter().rev() {
            if point_in_node(n, cx, cy) {
                return Some(n.id);
            }
        }
        None
    }

    pub fn hit_edge_at(&self, cx: i32, cy: i32) -> Option<u32> {
        for e in self.edges.iter().rev() {
            let Some(from) = self.node_by_id(e.from) else {
                continue;
            };
            let Some(to) = self.node_by_id(e.to) else {
                continue;
            };
            let rev = self
                .edges
                .iter()
                .any(|o| o.id != e.id && o.from == e.to && o.to == e.from);
            let sign = if !rev {
                0
            } else if e.from < e.to {
                -1
            } else {
                1
            };
            let route = compute_edge_route(from, to, self.orthogonal, rev, sign);
            if point_hits_edge(&route, cx, cy, !e.label.trim().is_empty()) {
                return Some(e.id);
            }
        }
        None
    }

    pub fn begin_canvas_press(&mut self, cx: i32, cy: i32) -> bool {
        self.focus = FocusField::None;
        if let Some(hit_id) = self.hit_node_at(cx, cy) {
            if self.connect_mode {
                if let Some(from_id) = self.selected_node {
                    if from_id != hit_id {
                        let lbl = self
                            .selected_edge_ref()
                            .map(|e| e.label.clone())
                            .filter(|s| !s.trim().is_empty())
                            .unwrap_or_else(|| String::from("flow"));
                        self.connect_nodes(from_id, hit_id, &lbl);
                        return true;
                    }
                }
                self.connect_mode = false;
            }

            self.selected_node = Some(hit_id);
            self.ensure_valid_connect_target();
            if let Some((nx, ny, code_id, label)) = self
                .node_by_id(hit_id)
                .map(|n| (n.x, n.y, n.code_id.clone(), n.label.clone()))
            {
                self.drag = Some(DragState {
                    node_id: hit_id,
                    grab_dx: cx - nx,
                    grab_dy: cy - ny,
                    orig_x: nx,
                    orig_y: ny,
                    moved: false,
                });
                self.status = format!("Selected {code_id} ({label})");
            }
            return true;
        }

        if let Some(eid) = self.hit_edge_at(cx, cy) {
            self.selected_edge = Some(eid);
            self.connect_mode = false;
            if let Some(e) = self.selected_edge_ref() {
                self.status = format!("Selected Edge #{} ({})", e.id, e.label);
            }
            return true;
        }

        self.connect_mode = false;
        false
    }

    pub fn update_canvas_drag(&mut self, cx: i32, cy: i32) -> bool {
        let Some(mut st) = self.drag else {
            return false;
        };
        let Some(n) = self.nodes.iter_mut().find(|n| n.id == st.node_id) else {
            self.drag = None;
            return false;
        };
        let mut nx = cx - st.grab_dx;
        let mut ny = cy - st.grab_dy;
        if self.snap_to_grid {
            nx = snap_coord(nx, GRID_STEP);
            ny = snap_coord(ny, GRID_STEP);
        }
        nx = nx.clamp(8, CANVAS_WORLD_W - n.w - 8);
        ny = ny.clamp(30, CANVAS_WORLD_H - n.h - 8);
        if nx != n.x || ny != n.y {
            n.x = nx;
            n.y = ny;
            st.moved = true;
            self.drag = Some(st);
            self.status = format!("Dragging {} -> ({}, {})", n.code_id, nx, ny);
            true
        } else {
            false
        }
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let Some(st) = self.drag.take() else {
            return false;
        };
        if !st.moved {
            return false;
        }
        // Build pre-drag snapshot with original coords for Undo!
        let mut pre = self.snapshot();
        if let Some(orig_node) = pre.nodes.iter_mut().find(|n| n.id == st.node_id) {
            orig_node.x = st.orig_x;
            orig_node.y = st.orig_y;
        }
        self.undo_stack.push(pre);
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
        if let Some(n) = self.node_by_id(st.node_id) {
            self.status = format!("Moved {} to ({}, {})", n.code_id, n.x, n.y);
        }
        true
    }

    // ========================================================================
    // Bidirectional Mermaid Code Parsing & Live Updates
    // ========================================================================

    pub fn apply_mermaid_text(&mut self) -> Result<(), String> {
        let parsed = match parse_mermaid(&self.mermaid_text) {
            Ok(p) => p,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_MERMAID_CODE, "mermaid.parse", "mermaid", &e);
                return Err(e);
            }
        };
        self.push_undo();
        self.mode = parsed.mode;
        self.layout_dir = parsed.layout_dir;
        self.nodes = parsed.nodes;
        self.edges = parsed.edges;
        auto_layout_graph(&mut self.nodes, &self.edges, self.layout_dir, self.snap_to_grid);
        self.next_node_id = self.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        self.next_edge_id = self.edges.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.selected_node = self.nodes.first().map(|n| n.id);
        self.selected_edge = self.edges.first().map(|e| e.id);
        self.connect_mode = false;
        self.mermaid_dirty = false;
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = format!(
            "Parsed Mermaid ({} {}: {} nodes, {} edges)",
            self.mode.full_name(),
            self.layout_dir.code(),
            self.nodes.len(),
            self.edges.len()
        );
        Ok(())
    }

    pub fn load_next_demo_mermaid(&mut self) {
        let snippet = MERMAID_DEMO_SNIPPETS[self.demo_idx % MERMAID_DEMO_SNIPPETS.len()];
        self.demo_idx = (self.demo_idx + 1) % MERMAID_DEMO_SNIPPETS.len();
        self.mermaid_text = String::from(snippet);
        self.mermaid_scroll = 0;
        let _ = self.apply_mermaid_text();
    }

    /// Execute direct zero-coordinate canvas semantic commands (`NID_CANVAS` `SetValue`).
    pub fn exec_canvas_command(&mut self, cmd: &str) -> Result<(), String> {
        let trimmed = cmd.trim();
        if trimmed.is_empty() {
            return Err(String::from("Empty canvas command"));
        }
        // Allow direct Mermaid snippet paste on canvas too!
        if trimmed.starts_with("flowchart ")
            || trimmed.starts_with("graph ")
            || trimmed.starts_with("sequenceDiagram")
            || trimmed.starts_with("erDiagram")
            || trimmed.contains("-->")
        {
            self.mermaid_text = String::from(trimmed);
            return self.apply_mermaid_text();
        }

        let parts: Vec<&str> = trimmed.split_whitespace().collect();
        match parts[0].to_ascii_lowercase().as_str() {
            "select" if parts.len() >= 2 => {
                let target = parts[1];
                let found = self
                    .nodes
                    .iter()
                    .find(|n| n.code_id.eq_ignore_ascii_case(target) || format!("{}", n.id) == target)
                    .map(|n| n.id);
                if let Some(id) = found {
                    self.selected_node = Some(id);
                    self.ensure_valid_connect_target();
                    self.status = format!("Selected {target}");
                    Ok(())
                } else {
                    Err(format!("Node not found: {target}"))
                }
            }
            "move" if parts.len() >= 4 => {
                let target = parts[1];
                let nx = parts[2].parse::<i32>().map_err(|_| String::from("Invalid x"))?;
                let ny = parts[3].parse::<i32>().map_err(|_| String::from("Invalid y"))?;
                let found = self
                    .nodes
                    .iter()
                    .find(|n| n.code_id.eq_ignore_ascii_case(target) || format!("{}", n.id) == target)
                    .map(|n| n.id)
                    .ok_or_else(|| format!("Node not found: {target}"))?;
                self.push_undo();
                if let Some(n) = self.nodes.iter_mut().find(|n| n.id == found) {
                    let fx = if self.snap_to_grid { snap_coord(nx, GRID_STEP) } else { nx };
                    let fy = if self.snap_to_grid { snap_coord(ny, GRID_STEP) } else { ny };
                    n.x = fx.clamp(8, CANVAS_WORLD_W - n.w - 8);
                    n.y = fy.clamp(30, CANVAS_WORLD_H - n.h - 8);
                    self.selected_node = Some(found);
                    self.status = format!("Moved {} to ({}, {})", n.code_id, n.x, n.y);
                }
                Ok(())
            }
            "add" => {
                let shape = parts
                    .get(1)
                    .map(|s| NodeShape::parse_key(&s.to_ascii_lowercase()))
                    .unwrap_or(NodeShape::Rounded);
                let label = if parts.len() >= 3 {
                    parts[2..].join(" ")
                } else {
                    String::from("New Node")
                };
                self.add_node(Some(shape), Some(&label))
                    .map(|_| ())
                    .ok_or_else(|| String::from("Node limit reached"))
            }
            "connect" if parts.len() >= 3 => {
                let from_id = self
                    .nodes
                    .iter()
                    .find(|n| n.code_id.eq_ignore_ascii_case(parts[1]) || format!("{}", n.id) == parts[1])
                    .map(|n| n.id)
                    .ok_or_else(|| String::from("From node not found"))?;
                let to_id = self
                    .nodes
                    .iter()
                    .find(|n| n.code_id.eq_ignore_ascii_case(parts[2]) || format!("{}", n.id) == parts[2])
                    .map(|n| n.id)
                    .ok_or_else(|| String::from("To node not found"))?;
                let lbl = if parts.len() >= 4 {
                    parts[3..].join(" ")
                } else {
                    String::from("flow")
                };
                self.connect_nodes(from_id, to_id, &lbl)
                    .map(|_| ())
                    .ok_or_else(|| String::from("Edge limit reached"))
            }
            "preset" if parts.len() >= 2 => {
                let m = match parts[1].to_ascii_lowercase().as_str() {
                    "seq" | "sequence" => DiagramMode::Sequence,
                    "erd" => DiagramMode::Erd,
                    "arch" | "architecture" => DiagramMode::Architecture,
                    _ => DiagramMode::Flowchart,
                };
                self.load_preset(m);
                Ok(())
            }
            "layout" if parts.len() >= 2 => {
                let d = if parts[1].eq_ignore_ascii_case("td") {
                    LayoutDir::Td
                } else {
                    LayoutDir::Lr
                };
                self.apply_auto_layout(d);
                Ok(())
            }
            _ => Err(format!("Unknown canvas command: {trimmed}")),
        }
    }

    // ========================================================================
    // Industry Exports & File I/O (`FsBackend`)
    // ========================================================================

    pub fn export_dir(&self) -> String {
        parent_dir(&self.file_path).unwrap_or_else(|| String::from("/home"))
    }

    pub fn render_svg_string(&self) -> String {
        render_svg(
            &self.title,
            self.mode,
            self.layout_dir,
            self.orthogonal,
            self.show_grid,
            &self.nodes,
            &self.edges,
        )
    }

    pub fn render_png_bytes(&self) -> Result<(u32, u32, Vec<u8>), String> {
        render_png(
            &self.title,
            self.mode,
            self.layout_dir,
            self.orthogonal,
            self.show_grid,
            &self.nodes,
            &self.edges,
        )
    }

    pub fn render_pdf_bytes(&self) -> Vec<u8> {
        render_pdf(
            &self.title,
            self.mode,
            self.layout_dir,
            self.orthogonal,
            &self.nodes,
            &self.edges,
        )
    }

    pub fn serialize_project(&self) -> String {
        let proj = ProjectData {
            mode: self.mode,
            title: self.title.clone(),
            layout_dir: self.layout_dir,
            orthogonal: self.orthogonal,
            snap_to_grid: self.snap_to_grid,
            show_grid: self.show_grid,
            nodes: self.nodes.clone(),
            edges: self.edges.clone(),
        };
        serialize_project_json(&proj)
    }

    pub fn load_project_str(&mut self, json: &str) -> Result<(), String> {
        let proj = parse_project_json(json)?;
        if proj.nodes.is_empty() {
            return Err(String::from("Project contains no nodes"));
        }
        self.push_undo();
        self.mode = proj.mode;
        self.title = proj.title;
        self.layout_dir = proj.layout_dir;
        self.orthogonal = proj.orthogonal;
        self.snap_to_grid = proj.snap_to_grid;
        self.show_grid = proj.show_grid;
        self.nodes = proj.nodes;
        self.edges = proj.edges;
        self.next_node_id = self.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        self.next_edge_id = self.edges.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.selected_node = self.nodes.first().map(|n| n.id);
        self.selected_edge = self.edges.first().map(|e| e.id);
        self.connect_mode = false;
        self.ensure_valid_connect_target();
        self.sync_mermaid_from_graph();
        self.status = format!(
            "Loaded {} ({} nodes, {} edges)",
            self.title,
            self.nodes.len(),
            self.edges.len()
        );
        Ok(())
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}/diagram.svg", self.export_dir().trim_end_matches('/'));
        let svg = self.render_svg_string();
        if let Err(e) = fs.write_file(&path, svg.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_EXPORT_SVG, "export.svg", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported SVG -> {path} ({} B)", svg.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.svg",
            &path,
            &format!("{}B {}N {}E", svg.len(), self.nodes.len(), self.edges.len()),
        );
        Ok(path)
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}/diagram.png", self.export_dir().trim_end_matches('/'));
        let (w, h, bytes) = match self.render_png_bytes() {
            Ok(v) => v,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_EXPORT_PNG, "export.png", &path, &e);
                return Err(e);
            }
        };
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_EXPORT_PNG, "export.png", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported PNG {w}x{h} -> {path} ({} B)", bytes.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            &path,
            &format!("{}x{} {}B", w, h, bytes.len()),
        );
        Ok(path)
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}/diagram.pdf", self.export_dir().trim_end_matches('/'));
        let bytes = self.render_pdf_bytes();
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_EXPORT_PDF, "export.pdf", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported A4 PDF -> {path} ({} B)", bytes.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(path)
    }

    pub fn export_mmd_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = format!("{}/diagram.mmd", self.export_dir().trim_end_matches('/'));
        if !self.mermaid_dirty {
            self.sync_mermaid_from_graph();
        }
        if let Err(e) = fs.write_file(&path, self.mermaid_text.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_EXPORT_MMD, "export.mmd", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported Mermaid -> {path} ({} B)", self.mermaid_text.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.mmd",
            &path,
            &format!("{}B", self.mermaid_text.len()),
        );
        Ok(path)
    }

    pub fn load_mmd_from_fs(&mut self, fs: &dyn FsBackend) -> Result<String, String> {
        let path = format!("{}/diagram.mmd", self.export_dir().trim_end_matches('/'));
        let data = match fs.read_file(&path, 256 * 1024) {
            Ok(d) => d,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_LOAD_MMD, "load.mmd", &path, &e);
                return Err(e);
            }
        };
        let text = core::str::from_utf8(&data)
            .map_err(|_| String::from("Invalid UTF-8 in .mmd file"))?;
        self.mermaid_text = String::from(text);
        self.apply_mermaid_text()?;
        self.status = format!("Loaded Mermaid <- {path}");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "load.mmd",
            &path,
            &format!("{}N {}E", self.nodes.len(), self.edges.len()),
        );
        Ok(path)
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from("/home/diagram.chart.json")
        } else {
            self.file_path.clone()
        };
        let json = self.serialize_project();
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_SAVE, "project.save", &path, &e);
            return Err(e);
        }
        self.status = format!("Saved project -> {path} ({} B)", json.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.save",
            &path,
            &format!("{}B {}N {}E", json.len(), self.nodes.len(), self.edges.len()),
        );
        Ok(path)
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<String, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from("/home/diagram.chart.json")
        } else {
            self.file_path.clone()
        };
        let data = match fs.read_file(&path, 512 * 1024) {
            Ok(d) => d,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_LOAD, "project.load", &path, &e);
                return Err(e);
            }
        };
        let text = core::str::from_utf8(&data)
            .map_err(|_| String::from("Invalid UTF-8 in .chart.json"))?;
        if let Err(e) = self.load_project_str(text) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_LOAD, "project.load", &path, &e);
            return Err(e);
        }
        self.status = format!("Loaded project <- {path}");
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.load",
            &path,
            &format!("{}N {}E", self.nodes.len(), self.edges.len()),
        );
        Ok(path)
    }
}
