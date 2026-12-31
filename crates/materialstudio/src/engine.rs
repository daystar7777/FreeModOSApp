//! Pure-Rust layout geometry (`900x600`), hit-testing, state management,
//! `.mgraph.json` persistence, and 4-map PBR PNG pack export for MaterialStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::{encode_png, FsBackend, RgbaImage};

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

use crate::graph::{
    GraphHistory, MaterialGraph, NodeKind, ParamField, PresetKind, NODE_W,
};
use crate::mgraph::{parse_mgraph_json, serialize_mgraph_json};
use crate::pbr::{build_2d_preview, render_pbr_sphere_with_lut, SphereLut, SPHERE_RENDER_SIZE};
use crate::proc_eval::{evaluate_graph, PbrChannel, PbrMaps};

pub const WIN_X: i32 = 58;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const PREVIEW_2D_SIZE: u32 = 180;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Graph,
    Filename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Row 1 Toolbar
    SaveGraph,
    LoadGraph,
    ExportPbrPack,
    Undo,
    Redo,
    AutoLayout,
    ToggleRes,
    FilenameBox,
    // Row 2 Presets & Node actions
    Preset(PresetKind),
    DeleteNode,
    ClearWires,
    // Left Node Palette
    AddGenerator(NodeKind),
    AddFilter(NodeKind),
    WireToOutput,
    SelectNextNode,
    // Center Graph Canvas elements
    NodeOutputPin(u32),
    NodeInputPin(u32, u8),
    NodeBody(u32),
    GraphCanvas,
    // Bottom Parameter Inspector
    CycleMode,
    CyclePalette,
    ParamDec(ParamField),
    ParamInc(ParamField),
    LightYawDec,
    LightYawInc,
    // Right Preview Pane
    SphereViewport,
    Channel(PbrChannel),
    ToggleTile2x2,
}

#[derive(Debug, Clone)]
pub struct Layout {
    // Row 1 Toolbar
    pub toolbar: Rect,
    pub btn_save: Rect,
    pub btn_load: Rect,
    pub btn_export: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_layout: Rect,
    pub btn_res: Rect,
    pub filename_box: Rect,
    pub info_pill: Rect,

    // Row 2 Presets Strip
    pub preset_bar: Rect,
    pub preset_btns: [(PresetKind, Rect); 6],
    pub btn_del_node: Rect,
    pub btn_clear_wires: Rect,

    // Left Node Palette
    pub palette_panel: Rect,
    pub gen_btns: [(NodeKind, Rect); 7],
    pub filter_btns: [(NodeKind, Rect); 6],
    pub btn_wire_out: Rect,
    pub btn_next_node: Rect,

    // Center Graph Canvas
    pub graph_canvas: Rect,

    // Center Bottom Parameter Inspector
    pub inspector_panel: Rect,
    pub sel_node_label: Rect,
    pub btn_mode: Rect,
    pub btn_palette: Rect,
    pub param_rows: [(ParamField, Rect, Rect, Rect); 7], // (field, row, minus, plus)
    pub light_row: Rect,
    pub btn_light_dec: Rect,
    pub btn_light_inc: Rect,

    // Right Preview Pane
    pub preview_panel: Rect,
    pub sphere_box: Rect,
    pub sphere_rect: Rect,
    pub channel_btns: [(PbrChannel, Rect); 5],
    pub btn_tile_2x2: Rect,
    pub map_info_pill: Rect,
    pub map2d_box: Rect,
    pub map2d_rect: Rect,

    // Bottom Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    // Row 1: Action Toolbar (y = 36..66)
    let toolbar = Rect::new(8, 36, 892, 66);
    let y1 = 39;
    let h1 = 24;
    let btn_save = Rect::from_xywh(12, y1, 86, h1);
    let btn_load = Rect::from_xywh(102, y1, 86, h1);
    let btn_export = Rect::from_xywh(192, y1, 116, h1);
    let btn_undo = Rect::from_xywh(314, y1, 46, h1);
    let btn_redo = Rect::from_xywh(364, y1, 46, h1);
    let btn_layout = Rect::from_xywh(416, y1, 72, h1);
    let btn_res = Rect::from_xywh(492, y1, 68, h1);
    let filename_box = Rect::from_xywh(598, y1, 156, h1);
    let info_pill = Rect::new(758, y1, 888, y1 + h1);

    // Row 2: Curated Presets Strip (y = 70..98)
    let preset_bar = Rect::new(8, 70, 892, 98);
    let y2 = 73;
    let h2 = 22;
    let preset_specs: [(PresetKind, i32); 6] = [
        (PresetKind::BrushedSteel, 102),
        (PresetKind::RedBrickWall, 108),
        (PresetKind::OakWoodPlanks, 92),
        (PresetKind::CarraraMarble, 108),
        (PresetKind::CarbonFiberWeave, 98),
        (PresetKind::SciFiVoronoiArmor, 98),
    ];
    let mut px = 70;
    let mut preset_btns = [(PresetKind::BrushedSteel, Rect::EMPTY); 6];
    for (i, &(kind, w)) in preset_specs.iter().enumerate() {
        preset_btns[i] = (kind, Rect::from_xywh(px, y2, w, h2));
        px += w + 4;
    }
    let btn_del_node = Rect::from_xywh(704, y2, 88, h2);
    let btn_clear_wires = Rect::from_xywh(796, y2, 92, h2);

    // Left Node Palette (x = 8..134, y = 102..566)
    let palette_panel = Rect::new(8, 102, 134, 566);
    let mut gen_btns = [(NodeKind::PerlinFbm, Rect::EMPTY); 7];
    for (i, &kind) in NodeKind::GENERATORS.iter().enumerate() {
        gen_btns[i] = (kind, Rect::from_xywh(14, 124 + (i as i32) * 26, 114, 23));
    }
    let mut filter_btns = [(NodeKind::Blend, Rect::EMPTY); 6];
    for (i, &kind) in NodeKind::FILTERS.iter().enumerate() {
        filter_btns[i] = (kind, Rect::from_xywh(14, 328 + (i as i32) * 26, 114, 23));
    }
    let btn_wire_out = Rect::from_xywh(14, 494, 114, 26);
    let btn_next_node = Rect::from_xywh(14, 526, 114, 26);

    // Center Interactive Node Graph Canvas (x = 140..618, y = 102..410, 478x308)
    let graph_canvas = Rect::new(140, 102, 618, 410);

    // Center Bottom Parameter Inspector (x = 140..618, y = 416..566)
    let inspector_panel = Rect::new(140, 416, 618, 566);
    let sel_node_label = Rect::new(148, 420, 380, 442);
    let btn_mode = Rect::from_xywh(386, 420, 110, 22);
    let btn_palette = Rect::from_xywh(500, 420, 112, 22);

    let param_specs: [(ParamField, i32, i32); 7] = [
        (ParamField::Scale, 0, 0),
        (ParamField::Octaves, 0, 1),
        (ParamField::Seed, 0, 2),
        (ParamField::Contrast, 0, 3),
        (ParamField::Roughness, 1, 0),
        (ParamField::Metallic, 1, 1),
        (ParamField::NormalStrength, 1, 2),
    ];
    let mut param_rows = [(ParamField::Scale, Rect::EMPTY, Rect::EMPTY, Rect::EMPTY); 7];
    for (i, &(field, col, row_idx)) in param_specs.iter().enumerate() {
        let rx = if col == 0 { 148 } else { 384 };
        let ry = 448 + row_idx * 28;
        let row = Rect::from_xywh(rx, ry, 228, 24);
        let minus = Rect::from_xywh(rx + 154, ry, 34, 24);
        let plus = Rect::from_xywh(rx + 192, ry, 34, 24);
        param_rows[i] = (field, row, minus, plus);
    }
    let light_row = Rect::from_xywh(384, 532, 228, 24);
    let btn_light_dec = Rect::from_xywh(538, 532, 34, 24);
    let btn_light_inc = Rect::from_xywh(576, 532, 34, 24);

    // Right Preview Pane (x = 624..892, y = 102..566)
    let preview_panel = Rect::new(624, 102, 892, 566);
    let sphere_box = Rect::from_xywh(632, 128, 252, 184);
    let sphere_rect = Rect::from_xywh(670, 132, 176, 176);

    let mut channel_btns = [(PbrChannel::Albedo, Rect::EMPTY); 5];
    let mut cx = 632;
    for (i, &ch) in PbrChannel::ALL.iter().enumerate() {
        let w = if i == 4 { 48 } else { 47 };
        channel_btns[i] = (ch, Rect::from_xywh(cx, 320, w, 22));
        cx += w + 4;
    }
    let btn_tile_2x2 = Rect::from_xywh(632, 346, 134, 22);
    let map_info_pill = Rect::from_xywh(770, 346, 114, 22);
    let map2d_box = Rect::from_xywh(632, 372, 252, 188);
    let map2d_rect = Rect::from_xywh(668, 376, 180, 180);

    // Bottom Status Bar (y = 570..594)
    let status_bar = Rect::new(8, 570, 892, 594);

    Layout {
        toolbar,
        btn_save,
        btn_load,
        btn_export,
        btn_undo,
        btn_redo,
        btn_layout,
        btn_res,
        filename_box,
        info_pill,
        preset_bar,
        preset_btns,
        btn_del_node,
        btn_clear_wires,
        palette_panel,
        gen_btns,
        filter_btns,
        btn_wire_out,
        btn_next_node,
        graph_canvas,
        inspector_panel,
        sel_node_label,
        btn_mode,
        btn_palette,
        param_rows,
        light_row,
        btn_light_dec,
        btn_light_inc,
        preview_panel,
        sphere_box,
        sphere_rect,
        channel_btns,
        btn_tile_2x2,
        map_info_pill,
        map2d_box,
        map2d_rect,
        status_bar,
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    if l.btn_save.contains_point(x, y) { return Some(Hit::SaveGraph); }
    if l.btn_load.contains_point(x, y) { return Some(Hit::LoadGraph); }
    if l.btn_export.contains_point(x, y) { return Some(Hit::ExportPbrPack); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_layout.contains_point(x, y) { return Some(Hit::AutoLayout); }
    if l.btn_res.contains_point(x, y) { return Some(Hit::ToggleRes); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    for &(preset, r) in &l.preset_btns {
        if r.contains_point(x, y) {
            return Some(Hit::Preset(preset));
        }
    }
    if l.btn_del_node.contains_point(x, y) { return Some(Hit::DeleteNode); }
    if l.btn_clear_wires.contains_point(x, y) { return Some(Hit::ClearWires); }

    for &(kind, r) in &l.gen_btns {
        if r.contains_point(x, y) {
            return Some(Hit::AddGenerator(kind));
        }
    }
    for &(kind, r) in &l.filter_btns {
        if r.contains_point(x, y) {
            return Some(Hit::AddFilter(kind));
        }
    }
    if l.btn_wire_out.contains_point(x, y) { return Some(Hit::WireToOutput); }
    if l.btn_next_node.contains_point(x, y) { return Some(Hit::SelectNextNode); }

    // Node Graph Canvas: check pins first (reverse z-order), then node cards, then canvas
    if l.graph_canvas.contains_point(x, y) {
        let gx = x - l.graph_canvas.left;
        let gy = y - l.graph_canvas.top;
        for n in state.graph.nodes.iter().rev() {
            if n.kind.output_pin().is_some() {
                let (px, py) = n.output_pin_pos();
                if (gx - px).abs() <= 9 && (gy - py).abs() <= 9 {
                    return Some(Hit::NodeOutputPin(n.id));
                }
            }
            for pin_idx in 0..n.kind.input_pins().len() {
                let (px, py) = n.input_pin_pos(pin_idx);
                if (gx - px).abs() <= 9 && (gy - py).abs() <= 9 {
                    return Some(Hit::NodeInputPin(n.id, pin_idx as u8));
                }
            }
        }
        for n in state.graph.nodes.iter().rev() {
            let r = Rect::from_xywh(n.x, n.y, NODE_W, n.kind.height());
            if r.contains_point(gx, gy) {
                return Some(Hit::NodeBody(n.id));
            }
        }
        return Some(Hit::GraphCanvas);
    }

    if l.btn_mode.contains_point(x, y) { return Some(Hit::CycleMode); }
    if l.btn_palette.contains_point(x, y) { return Some(Hit::CyclePalette); }
    for &(field, _, minus, plus) in &l.param_rows {
        if minus.contains_point(x, y) { return Some(Hit::ParamDec(field)); }
        if plus.contains_point(x, y) { return Some(Hit::ParamInc(field)); }
    }
    if l.btn_light_dec.contains_point(x, y) { return Some(Hit::LightYawDec); }
    if l.btn_light_inc.contains_point(x, y) { return Some(Hit::LightYawInc); }

    if l.sphere_box.contains_point(x, y) { return Some(Hit::SphereViewport); }
    for &(ch, r) in &l.channel_btns {
        if r.contains_point(x, y) {
            return Some(Hit::Channel(ch));
        }
    }
    if l.btn_tile_2x2.contains_point(x, y) { return Some(Hit::ToggleTile2x2); }

    None
}

// ============================================================================
// Application State & Operations
// ============================================================================

pub struct AppState {
    pub graph: MaterialGraph,
    pub history: GraphHistory,
    pub active_preset: Option<PresetKind>,
    pub maps: PbrMaps,
    pub sphere_lut: SphereLut,
    pub sphere_preview: RgbaImage,
    pub map2d_preview: RgbaImage,
    pub preview_channel: PbrChannel,
    pub tile_2x2: bool,
    pub light_yaw_deg: i32,
    pub focus: FocusArea,
    pub filename: String,
    pub pending_wire_from: Option<u32>,
    pub drag_wire_cursor: Option<(i32, i32)>,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let graph = MaterialGraph::from_preset(PresetKind::RedBrickWall);
        let maps = evaluate_graph(&graph);
        let light_yaw_deg = 32;
        let sphere_lut = SphereLut::new(SPHERE_RENDER_SIZE);
        let sphere_preview = render_pbr_sphere_with_lut(&maps, &sphere_lut, light_yaw_deg);
        let map2d_preview = build_2d_preview(&maps, PbrChannel::Albedo, false, PREVIEW_2D_SIZE);
        let mut sem_log = SemanticLogger::new("materialstudio");
        let start_detail = format!(
            "preset={} nodes={} res={}x{}",
            graph.preset_label,
            graph.nodes.len(),
            graph.map_size,
            graph.map_size
        );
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
            "materialstudio",
            &start_detail,
        );
        Self {
            graph,
            history: GraphHistory::new(),
            active_preset: Some(PresetKind::RedBrickWall),
            maps,
            sphere_lut,
            sphere_preview,
            map2d_preview,
            preview_channel: PbrChannel::Albedo,
            tile_2x2: false,
            light_yaw_deg,
            focus: FocusArea::Graph,
            filename: String::from("brick"),
            pending_wire_from: None,
            drag_wire_cursor: None,
            status: String::from("Ready — Red Brick Wall PBR graph (128x128 seamless)"),
            sem_log,
        }
    }

    pub fn reevaluate(&mut self) {
        self.maps = evaluate_graph(&self.graph);
        self.sphere_preview =
            render_pbr_sphere_with_lut(&self.maps, &self.sphere_lut, self.light_yaw_deg);
        self.map2d_preview = build_2d_preview(
            &self.maps,
            self.preview_channel,
            self.tile_2x2,
            PREVIEW_2D_SIZE,
        );
    }

    pub fn refresh_sphere(&mut self) {
        self.sphere_preview =
            render_pbr_sphere_with_lut(&self.maps, &self.sphere_lut, self.light_yaw_deg);
    }

    pub fn refresh_2d(&mut self) {
        self.map2d_preview = build_2d_preview(
            &self.maps,
            self.preview_channel,
            self.tile_2x2,
            PREVIEW_2D_SIZE,
        );
    }

    pub fn push_undo(&mut self) {
        self.history.push(self.graph.clone());
    }

    pub fn undo(&mut self) -> bool {
        if self.history.undo(&mut self.graph) {
            self.pending_wire_from = None;
            self.reevaluate();
            self.status = format!("Undo (history: {})", self.history.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.history.redo(&mut self.graph) {
            self.pending_wire_from = None;
            self.reevaluate();
            self.status = format!("Redo (left: {})", self.history.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn load_preset(&mut self, preset: PresetKind) {
        self.push_undo();
        let res = self.graph.map_size;
        let mut g = MaterialGraph::from_preset(preset);
        g.map_size = res;
        self.graph = g;
        self.active_preset = Some(preset);
        self.filename = String::from(preset.default_stem());
        self.pending_wire_from = None;
        self.reevaluate();
        self.status = format!(
            "Loaded preset: {} ({} nodes, {}px)",
            preset.label(),
            self.graph.nodes.len(),
            self.graph.map_size
        );
    }

    pub fn add_node(&mut self, kind: NodeKind) -> Option<u32> {
        self.push_undo();
        if let Some(id) = self.graph.add_node(kind) {
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("Added {} node (#{})", kind.label(), id);
            Some(id)
        } else {
            self.status = String::from("Node limit reached (max 24)");
            self.sem_log.log_error(
                now_ms(),
                0,
                "node.add",
                kind.label(),
                "node limit reached (max 24)",
            );
            None
        }
    }

    pub fn delete_selected_node(&mut self) -> bool {
        self.push_undo();
        if self.graph.delete_selected_node() {
            self.active_preset = None;
            self.pending_wire_from = None;
            self.reevaluate();
            self.status = String::from("Deleted selected node");
            true
        } else {
            // Revert unused snapshot
            let _ = self.history.undo(&mut self.graph);
            self.status = String::from("Cannot delete PBR Output sink");
            self.sem_log.log_error(
                now_ms(),
                0,
                "node.delete",
                "PBR Output",
                "cannot delete PBR Output sink",
            );
            false
        }
    }

    pub fn clear_selected_wires(&mut self) -> bool {
        self.push_undo();
        if self.graph.clear_selected_wires() {
            self.active_preset = None;
            self.reevaluate();
            self.status = String::from("Cleared wires on selected node");
            true
        } else {
            let _ = self.history.undo(&mut self.graph);
            self.status = String::from("No wires connected to selected node");
            false
        }
    }

    pub fn wire_selected_to_output(&mut self) -> bool {
        self.push_undo();
        if self.graph.quick_wire_selected_to_output() {
            self.active_preset = None;
            self.reevaluate();
            self.status = String::from("Wired selected node to PBR Output");
            true
        } else {
            let _ = self.history.undo(&mut self.graph);
            self.status = String::from("Select a generator or filter to wire to PBR Output");
            false
        }
    }

    pub fn connect_pins(&mut self, from_node: u32, to_node: u32, to_pin: u8) -> bool {
        if self.graph.would_create_cycle(from_node, to_node) {
            self.status = String::from("Rejected wire: would create a DAG cycle");
            self.sem_log.log_error(
                now_ms(),
                0,
                "wire.connect",
                &format!("#{}->#{}", from_node, to_node),
                "rejected DAG cycle",
            );
            return false;
        }
        self.push_undo();
        if self.graph.connect(from_node, to_node, to_pin) {
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("Wired #{} -> #{} pin {}", from_node, to_node, to_pin);
            true
        } else {
            let _ = self.history.undo(&mut self.graph);
            self.status = String::from("Invalid wire connection");
            self.sem_log.log_error(
                now_ms(),
                0,
                "wire.connect",
                &format!("#{}->#{}", from_node, to_node),
                "invalid wire connection",
            );
            false
        }
    }

    pub fn auto_layout(&mut self) {
        self.push_undo();
        self.graph.auto_layout();
        self.status = String::from("Applied topological auto-layout");
    }

    pub fn toggle_resolution(&mut self) {
        let next = if self.graph.map_size == 128 { 256 } else { 128 };
        self.set_resolution(next);
    }

    pub fn set_resolution(&mut self, size: u32) {
        let clamped = if size >= 256 { 256 } else { 128 };
        if self.graph.map_size != clamped {
            self.push_undo();
            self.graph.map_size = clamped;
            self.reevaluate();
        }
        self.status = format!(
            "Procedural resolution: {}x{}",
            self.graph.map_size, self.graph.map_size
        );
    }

    pub fn select_node(&mut self, id: u32) {
        if let Some(n) = self.graph.find_node(id) {
            let nm = n.name.clone();
            let kd = n.kind.label();
            self.graph.selected_node = id;
            self.status = format!("Selected #{} '{}' ({})", id, nm, kd);
        }
    }

    pub fn select_next_node(&mut self) {
        self.graph.select_next_node();
        if let Some(n) = self.graph.selected() {
            self.status = format!("Selected #{} '{}' ({})", n.id, n.name, n.kind.label());
        }
    }

    pub fn select_prev_node(&mut self) {
        self.graph.select_prev_node();
        if let Some(n) = self.graph.selected() {
            self.status = format!("Selected #{} '{}' ({})", n.id, n.name, n.kind.label());
        }
    }

    pub fn step_param(&mut self, field: ParamField, sign: i32) {
        let delta = match field {
            ParamField::Scale => sign,
            ParamField::Octaves => sign,
            ParamField::Seed => sign * 7,
            ParamField::Contrast => sign * 10,
            ParamField::Roughness => sign * 5,
            ParamField::Metallic => sign * 10,
            ParamField::NormalStrength => sign * 10,
        };
        self.push_undo();
        if let Some(n) = self.graph.selected_mut() {
            n.params.step(field, delta);
            let val = n.params.get(field);
            let nm = n.name.clone();
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("{}: {:?} = {}", nm, field, val);
        }
    }

    pub fn set_param(&mut self, field: ParamField, val: i32) -> bool {
        if self.graph.selected().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(n) = self.graph.selected_mut() {
            n.params.set(field, val);
            let clamped = n.params.get(field);
            let nm = n.name.clone();
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("{}: {:?} = {}", nm, field, clamped);
            true
        } else {
            false
        }
    }

    pub fn cycle_mode(&mut self) {
        self.push_undo();
        if let Some(n) = self.graph.selected_mut() {
            let cnt = n.kind.mode_count();
            n.params.mode = (n.params.mode + 1) % cnt;
            let lbl = n.kind.mode_label(n.params.mode);
            let nm = n.name.clone();
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("{} mode -> {}", nm, lbl);
        }
    }

    pub fn set_mode(&mut self, mode: u8) -> bool {
        if self.graph.selected().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(n) = self.graph.selected_mut() {
            let cnt = n.kind.mode_count();
            n.params.mode = mode % cnt;
            let lbl = n.kind.mode_label(n.params.mode);
            let nm = n.name.clone();
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("{} mode -> {}", nm, lbl);
            true
        } else {
            false
        }
    }

    pub fn cycle_palette(&mut self) {
        self.push_undo();
        if let Some(n) = self.graph.selected_mut() {
            let pal_name = n.params.cycle_palette();
            let nm = n.name.clone();
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("{} palette -> {}", nm, pal_name);
        }
    }

    pub fn set_palette(&mut self, idx: usize) -> bool {
        if self.graph.selected().is_none() {
            return false;
        }
        self.push_undo();
        if let Some(n) = self.graph.selected_mut() {
            let pal_name = n.params.set_palette(idx);
            let nm = n.name.clone();
            self.active_preset = None;
            self.reevaluate();
            self.status = format!("{} palette -> {}", nm, pal_name);
            true
        } else {
            false
        }
    }

    pub fn set_channel(&mut self, ch: PbrChannel) {
        self.preview_channel = ch;
        self.refresh_2d();
        self.status = format!(
            "2D preview: {} ({})",
            ch.label(),
            if self.tile_2x2 { "2x2 tile" } else { "1x1" }
        );
    }

    pub fn toggle_tile_2x2(&mut self) {
        self.set_tile_2x2(!self.tile_2x2);
    }

    pub fn set_tile_2x2(&mut self, enabled: bool) {
        self.tile_2x2 = enabled;
        self.refresh_2d();
        self.status = if self.tile_2x2 {
            String::from("2x2 Seamless Tile Check: ON")
        } else {
            String::from("2x2 Seamless Tile Check: OFF")
        };
    }

    pub fn step_light_yaw(&mut self, delta_deg: i32) {
        self.set_light_yaw(self.light_yaw_deg + delta_deg);
    }

    pub fn set_light_yaw(&mut self, yaw_deg: i32) {
        self.light_yaw_deg = yaw_deg.rem_euclid(360);
        self.refresh_sphere();
        self.status = format!("3D PBR light angle: {} deg", self.light_yaw_deg);
    }

    pub fn set_filename(&mut self, text: &str) {
        let mut clean = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                if clean.len() < 36 {
                    clean.push(ch);
                }
            }
        }
        let stem = strip_mgraph_ext(clean.trim());
        if !stem.is_empty() {
            self.filename = String::from(stem);
            self.graph.name = self.filename.clone();
        }
    }

    pub fn push_filename_char(&mut self, ch: char) {
        if (ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.')) && self.filename.len() < 32 {
            self.filename.push(ch);
            self.graph.name = self.filename.clone();
        }
    }

    pub fn pop_filename_char(&mut self) {
        self.filename.pop();
        if !self.filename.is_empty() {
            self.graph.name = self.filename.clone();
        }
    }

    fn stem(&self) -> &str {
        let s = strip_mgraph_ext(self.filename.trim());
        if s.is_empty() { "material" } else { s }
    }

    // ------------------------------------------------------------------------
    // Persistence & Real Industry PBR PNG Pack Export
    // ------------------------------------------------------------------------

    #[cfg(not(target_os = "none"))]
    pub fn save_mgraph(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        self.save_mgraph_as(fs, LogActor::App)
    }

    pub fn save_mgraph_as(
        &mut self,
        fs: &mut impl FsBackend,
        actor: LogActor,
    ) -> Result<String, String> {
        let stem = String::from(self.stem());
        self.graph.name = stem.clone();
        let path = format!("/home/{}.mgraph.json", stem);
        let json = serialize_mgraph_json(&self.graph);
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.status = format!("Saved {} ({} B)", path, json.len());
                self.sem_log.log_file(
                    now_ms(),
                    actor,
                    "mgraph.save",
                    &path,
                    &format!("{}B {} nodes", json.len(), self.graph.nodes.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 10, "mgraph.save", &path, &e);
                Err(e)
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn load_mgraph(&mut self, fs: &impl FsBackend) -> Result<String, String> {
        self.load_mgraph_as(fs, LogActor::App)
    }

    pub fn load_mgraph_as(
        &mut self,
        fs: &impl FsBackend,
        actor: LogActor,
    ) -> Result<String, String> {
        let path = format!("/home/{}.mgraph.json", self.stem());
        let bytes = match fs.read_file(&path, 512 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 11, "mgraph.load", &path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let msg = String::from("Invalid UTF-8");
                self.sem_log.log_error(now_ms(), 11, "mgraph.load", &path, &msg);
                return Err(msg);
            }
        };
        let loaded = match parse_mgraph_json(text) {
            Ok(g) => g,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 11, "mgraph.load", &path, &e);
                return Err(e);
            }
        };
        self.push_undo();
        let count = loaded.nodes.len();
        self.graph = loaded;
        self.active_preset = None;
        self.pending_wire_from = None;
        self.reevaluate();
        self.status = format!("Loaded {} ({} nodes)", path, count);
        self.sem_log.log_file(
            now_ms(),
            actor,
            "mgraph.load",
            &path,
            &format!("{} nodes", count),
        );
        Ok(path)
    }

    /// Export all 4 standard PBR texture maps (`albedo`, `roughness`, `metallic`, `normal`)
    /// as real PNGs via `studio_io::encode_png`.
    #[cfg(not(target_os = "none"))]
    pub fn export_pbr_png_pack(&mut self, fs: &mut impl FsBackend) -> Result<Vec<String>, String> {
        self.export_pbr_png_pack_as(fs, LogActor::App)
    }

    pub fn export_pbr_png_pack_as(
        &mut self,
        fs: &mut impl FsBackend,
        actor: LogActor,
    ) -> Result<Vec<String>, String> {
        let stem = String::from(self.stem());
        let entries: [(&str, &RgbaImage); 4] = [
            ("albedo", &self.maps.albedo),
            ("roughness", &self.maps.roughness),
            ("metallic", &self.maps.metallic),
            ("normal", &self.maps.normal),
        ];
        let mut written = Vec::with_capacity(4);
        let mut total_bytes = 0usize;
        for (suffix, img) in entries {
            let path = format!("/home/{}_{}.png", stem, suffix);
            let png = encode_png(img);
            total_bytes += png.len();
            if let Err(e) = fs.write_file(&path, &png) {
                self.sem_log.log_error(now_ms(), 12, "pbr.export", &path, &e);
                return Err(e);
            }
            written.push(path);
        }
        let kb = (total_bytes + 512) / 1024;
        self.status = format!(
            "Exported 4 PBR PNGs (/home/{}_*.png, {}x{}, {} KiB)",
            stem, self.maps.size, self.maps.size, kb.max(1)
        );
        self.sem_log.log_file(
            now_ms(),
            actor,
            "pbr.export",
            &format!("/home/{}_*.png", stem),
            &format!("4 PNGs {}x{} {}KiB", self.maps.size, self.maps.size, kb.max(1)),
        );
        Ok(written)
    }

    /// Execute structured semantic graph commands on `NID_GRAPH` `SetValue`:
    /// - `select <node_id>`
    /// - `move <node_id> <x> <y>`
    /// - `connect <from_id> <to_id> <pin>`
    /// - `disconnect <to_id> <pin>`
    /// - `param <scale|octaves|seed|contrast|roughness|metallic|normal> <value>`
    pub fn execute_graph_command(&mut self, cmd: &str) -> bool {
        let mut parts = cmd.trim().split_whitespace();
        let Some(verb) = parts.next() else {
            return false;
        };
        match verb.to_ascii_lowercase().as_str() {
            "select" => {
                if let Some(id) = parts.next().and_then(|s| s.parse::<u32>().ok()) {
                    if self.graph.find_node(id).is_some() {
                        self.select_node(id);
                        return true;
                    }
                }
            }
            "move" => {
                let id = parts.next().and_then(|s| s.parse::<u32>().ok());
                let x = parts.next().and_then(|s| s.parse::<i32>().ok());
                let y = parts.next().and_then(|s| s.parse::<i32>().ok());
                if let (Some(id), Some(x), Some(y)) = (id, x, y) {
                    if self.graph.find_node(id).is_some() {
                        self.push_undo();
                        self.graph.move_node(id, x, y);
                        self.status = format!("Moved node #{} to ({},{})", id, x, y);
                        return true;
                    }
                }
            }
            "connect" => {
                let f = parts.next().and_then(|s| s.parse::<u32>().ok());
                let t = parts.next().and_then(|s| s.parse::<u32>().ok());
                let p = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
                if let (Some(f), Some(t)) = (f, t) {
                    return self.connect_pins(f, t, p);
                }
            }
            "disconnect" => {
                let t = parts.next().and_then(|s| s.parse::<u32>().ok());
                let p = parts.next().and_then(|s| s.parse::<u8>().ok()).unwrap_or(0);
                if let Some(t) = t {
                    self.push_undo();
                    if self.graph.disconnect_input(t, p) {
                        self.reevaluate();
                        self.status = format!("Disconnected #{} pin {}", t, p);
                        return true;
                    }
                }
            }
            "param" => {
                let field_s = parts.next().unwrap_or("").to_ascii_lowercase();
                let val = parts.next().and_then(|s| s.parse::<i32>().ok());
                let field = match field_s.as_str() {
                    "scale" => Some(ParamField::Scale),
                    "octaves" => Some(ParamField::Octaves),
                    "seed" => Some(ParamField::Seed),
                    "contrast" => Some(ParamField::Contrast),
                    "roughness" => Some(ParamField::Roughness),
                    "metallic" => Some(ParamField::Metallic),
                    "normal" | "normal_strength" => Some(ParamField::NormalStrength),
                    _ => None,
                };
                if let (Some(f), Some(v)) = (field, val) {
                    self.push_undo();
                    if let Some(n) = self.graph.selected_mut() {
                        n.params.set(f, v);
                        self.reevaluate();
                        self.status = format!("Set {:?} = {}", f, v);
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }
}

fn strip_mgraph_ext(name: &str) -> &str {
    let low = name.to_ascii_lowercase();
    for ext in [".mgraph.json", ".json", ".png"] {
        if low.ends_with(ext) && name.len() > ext.len() {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}
