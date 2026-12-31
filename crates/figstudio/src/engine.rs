//! FigStudio Pro — Document controller, 24-level Undo/Redo, Auto-Layout editing,
//! interactive Prototype Preview engine, drag/alignment tools, and `FsBackend` I/O.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, SemanticLogger};
use studio_io::FsBackend;

pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}

use crate::export::{export_html, export_project_json, export_svg, import_project_json};
use crate::model::{
    build_starter_prototype, generate_css_for_node, node_world_rect, recompute_auto_layout,
    root_frame_of, token_color, token_name, AutoLayoutMode, ColorRgba, ComponentKind, CrossAlign,
    FramePreset, NodeKind, UiNode,
};
use crate::render::render_png_bytes;

pub const MAX_UNDO: usize = 24;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudioMode {
    Design,
    Prototype,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Design,
    Prototype,
    Inspect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    NodeText,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Select,
    Frame,
    Button,
    Text,
    Input,
    Card,
    Avatar,
    Badge,
}

impl ToolKind {
    pub const ALL: [Self; 8] = [
        Self::Select,
        Self::Frame,
        Self::Button,
        Self::Text,
        Self::Input,
        Self::Card,
        Self::Avatar,
        Self::Badge,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Frame => "Frame",
            Self::Button => "Button",
            Self::Text => "Text",
            Self::Input => "Input",
            Self::Card => "Card",
            Self::Avatar => "Avatar",
            Self::Badge => "Badge",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Select => "Sel",
            Self::Frame => "Frm",
            Self::Button => "Btn",
            Self::Text => "Txt",
            Self::Input => "Inp",
            Self::Card => "Crd",
            Self::Avatar => "Avt",
            Self::Badge => "Bdg",
        }
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(Self::Select)
    }

    pub fn to_node_kind(self) -> Option<NodeKind> {
        match self {
            Self::Select => None,
            Self::Frame => Some(NodeKind::Frame),
            Self::Button => Some(NodeKind::Button),
            Self::Text => Some(NodeKind::Text),
            Self::Input => Some(NodeKind::Input),
            Self::Card => Some(NodeKind::Card),
            Self::Avatar => Some(NodeKind::Avatar),
            Self::Badge => Some(NodeKind::Badge),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignKind {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

impl AlignKind {
    pub const ALL: [Self; 6] = [
        Self::Left,
        Self::CenterH,
        Self::Right,
        Self::Top,
        Self::CenterV,
        Self::Bottom,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Left => "Align Left",
            Self::CenterH => "Align Center Horizontal",
            Self::Right => "Align Right",
            Self::Top => "Align Top",
            Self::CenterV => "Align Center Vertical",
            Self::Bottom => "Align Bottom",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Left => "L",
            Self::CenterH => "CH",
            Self::Right => "R",
            Self::Top => "T",
            Self::CenterV => "CV",
            Self::Bottom => "B",
        }
    }
}

#[derive(Debug, Clone)]
struct Snapshot {
    nodes: Vec<UiNode>,
    selected_id: Option<u32>,
    active_frame_id: u32,
    next_id: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct DragState {
    pub node_id: u32,
    pub start_cx: f32,
    pub start_cy: f32,
    pub orig_x: i32,
    pub orig_y: i32,
    pub pushed_undo: bool,
}

pub struct Document {
    pub title: String,
    pub nodes: Vec<UiNode>,
    pub next_id: u32,
    pub selected_id: Option<u32>,
    pub active_frame_id: u32,

    pub mode: StudioMode,
    pub tool: ToolKind,
    pub inspector_tab: InspectorTab,
    pub focus: FocusField,

    pub canvas_dark: bool,
    pub show_flows: bool,
    pub active_token_idx: usize,

    pub zoom: f32,
    pub fit_mode: bool,
    pub pan_x: f32,
    pub pan_y: f32,

    pub preview_frame_id: u32,
    pub preview_history: Vec<u32>,

    pub file_path: String,
    pub home_files: Vec<String>,
    pub layer_scroll: usize,
    pub dirty: bool,
    pub status: String,

    pub sem_log: SemanticLogger,

    pub drag: Option<DragState>,
    pub cursor_canvas: (i32, i32),

    undo_stack: Vec<Snapshot>,
    redo_stack: Vec<Snapshot>,
}

impl Document {
    pub fn new() -> Self {
        let (nodes, next_id, sel, active_frame) = build_starter_prototype();
        Self {
            title: String::from("FreeModOS Mobile & Dashboard UI"),
            nodes,
            next_id,
            selected_id: Some(sel),
            active_frame_id: active_frame,
            mode: StudioMode::Design,
            tool: ToolKind::Select,
            inspector_tab: InspectorTab::Design,
            focus: FocusField::None,
            canvas_dark: true,
            show_flows: true,
            active_token_idx: 0,
            zoom: 0.40,
            fit_mode: true,
            pan_x: 0.0,
            pan_y: 0.0,
            preview_frame_id: active_frame,
            preview_history: Vec::new(),
            file_path: String::from("/home/app_proto.fig.json"),
            home_files: Vec::new(),
            layer_scroll: 0,
            dirty: false,
            status: String::from("3-Screen Prototype ready — press P to preview live flows"),
            sem_log: SemanticLogger::new("figstudio"),
            drag: None,
            cursor_canvas: (0, 0),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn reset_starter_prototype(&mut self) {
        self.push_undo();
        let (nodes, next_id, sel, active_frame) = build_starter_prototype();
        self.title = String::from("FreeModOS Mobile & Dashboard UI");
        self.nodes = nodes;
        self.next_id = next_id;
        self.selected_id = Some(sel);
        self.active_frame_id = active_frame;
        self.preview_frame_id = active_frame;
        self.preview_history.clear();
        self.mode = StudioMode::Design;
        self.fit_mode = true;
        self.dirty = true;
        self.status = String::from("Loaded 3-screen FreeModOS prototype");
    }

    pub fn new_blank_project(&mut self) {
        self.push_undo();
        let mut frame = UiNode::new_frame(1, None, "Screen 1", 60, 48, 390, 720);
        frame.auto_layout = AutoLayoutMode::Vertical;
        frame.gap = 14;
        frame.pad_x = 18;
        frame.pad_y = 20;
        self.title = String::from("Untitled UI Prototype");
        self.nodes = alloc::vec![frame];
        self.next_id = 10;
        self.selected_id = Some(1);
        self.active_frame_id = 1;
        self.preview_frame_id = 1;
        self.preview_history.clear();
        self.mode = StudioMode::Design;
        self.fit_mode = true;
        self.dirty = true;
        self.status = String::from("New blank Mobile 390 frame created");
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            nodes: self.nodes.clone(),
            selected_id: self.selected_id,
            active_frame_id: self.active_frame_id,
            next_id: self.next_id,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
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
        self.redo_stack.push(self.snapshot());
        self.nodes = prev.nodes;
        self.selected_id = prev.selected_id;
        self.active_frame_id = prev.active_frame_id;
        self.next_id = prev.next_id;
        self.ensure_valid_frame_ids();
        self.dirty = true;
        self.status = format!("Undo ({} left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.nodes = next.nodes;
        self.selected_id = next.selected_id;
        self.active_frame_id = next.active_frame_id;
        self.next_id = next.next_id;
        self.ensure_valid_frame_ids();
        self.dirty = true;
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    fn ensure_valid_frame_ids(&mut self) {
        let first_top = self
            .nodes
            .iter()
            .find(|n| n.is_top_frame())
            .map(|n| n.id)
            .unwrap_or(1);
        if !self.nodes.iter().any(|n| n.id == self.active_frame_id && n.is_top_frame()) {
            self.active_frame_id = first_top;
        }
        if !self.nodes.iter().any(|n| n.id == self.preview_frame_id && n.is_top_frame()) {
            self.preview_frame_id = first_top;
        }
    }

    pub fn top_frames(&self) -> Vec<&UiNode> {
        self.nodes.iter().filter(|n| n.is_top_frame()).collect()
    }

    pub fn selected_node(&self) -> Option<&UiNode> {
        let id = self.selected_id?;
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn selected_node_mut(&mut self) -> Option<&mut UiNode> {
        let id = self.selected_id?;
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn select_node(&mut self, id: Option<u32>) {
        self.selected_id = id;
        if let Some(nid) = id {
            if let Some(rf) = root_frame_of(&self.nodes, nid) {
                self.active_frame_id = rf;
            }
        }
    }

    pub fn select_screen_by_index(&mut self, idx: usize) -> bool {
        let ids: Vec<u32> = self.top_frames().iter().map(|f| f.id).collect();
        let Some(&fid) = ids.get(idx) else {
            return false;
        };
        self.active_frame_id = fid;
        self.selected_id = Some(fid);
        if self.mode == StudioMode::Prototype {
            self.preview_go_frame(fid, true);
        } else {
            let name = self.node_name(fid);
            self.status = format!("Active screen: {name}");
        }
        true
    }

    pub fn node_name(&self, id: u32) -> String {
        self.nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.name.clone())
            .unwrap_or_else(|| format!("Node #{id}"))
    }

    pub fn selected_text(&self) -> &str {
        self.selected_node().map(|n| n.text.as_str()).unwrap_or("")
    }

    /// Generate live CSS for the selected node (or active screen frame if none selected).
    pub fn selected_css(&self) -> String {
        if let Some(n) = self.selected_node() {
            generate_css_for_node(&self.nodes, n)
        } else if let Some(f) = self.nodes.iter().find(|n| n.id == self.active_frame_id) {
            generate_css_for_node(&self.nodes, f)
        } else {
            String::from("/* Select a UI element to inspect CSS */")
        }
    }

    /// Return the container frame ID where newly inserted children should be placed.
    fn target_container_id(&self) -> u32 {
        if let Some(sel) = self.selected_node() {
            if sel.kind == NodeKind::Frame {
                return sel.id;
            }
            if let Some(pid) = sel.parent_id {
                if self.nodes.iter().any(|n| n.id == pid && n.kind == NodeKind::Frame) {
                    return pid;
                }
            }
        }
        self.active_frame_id
    }

    // ========================================================================
    // Adding Frames, Elements & Reusable Components
    // ========================================================================

    pub fn add_frame_preset(&mut self, preset: FramePreset) -> u32 {
        self.push_undo();
        let max_right = self
            .nodes
            .iter()
            .filter(|n| n.is_top_frame())
            .map(|n| n.x + n.w)
            .max()
            .unwrap_or(0);
        let nx = if max_right == 0 { 40 } else { max_right + 80 };
        let (w, h) = preset.size();
        let id = self.alloc_id();
        let screen_num = self.top_frames().len() + 1;
        let name = format!("{} #{}", preset.name(), screen_num);
        let mut frame = UiNode::new_frame(id, None, &name, nx, 48, w, h);
        frame.fill = ColorRgba::from_hex(0xF8FAFC);
        frame.stroke = Some(ColorRgba::from_hex(0x334155));
        frame.stroke_width = 2;
        frame.radius = if preset == FramePreset::Mobile390 { 24 } else { 16 };
        frame.auto_layout = AutoLayoutMode::Vertical;
        frame.gap = 14;
        frame.pad_x = 18;
        frame.pad_y = 20;
        frame.align_items = CrossAlign::Stretch;
        self.nodes.push(frame);
        self.active_frame_id = id;
        self.selected_id = Some(id);
        self.fit_mode = true;
        self.dirty = true;
        self.status = format!("Added {} frame ({}x{})", preset.name(), w, h);
        id
    }

    pub fn add_element(&mut self, kind: NodeKind) -> u32 {
        if kind == NodeKind::Frame {
            // Insert an Auto-Layout nested container frame inside active screen frame
            self.push_undo();
            let pid = self.active_frame_id;
            let id = self.alloc_id();
            let mut f = UiNode::new_frame(id, Some(pid), &format!("Auto Row #{id}"), 18, 24, 340, 72);
            f.fill = ColorRgba::from_hex(0xFFFFFF);
            f.stroke = Some(ColorRgba::from_hex(0xCBD5E1));
            f.stroke_width = 1;
            f.radius = 12;
            f.shadow = false;
            f.auto_layout = AutoLayoutMode::Horizontal;
            f.gap = 10;
            f.pad_x = 12;
            f.pad_y = 10;
            f.align_items = CrossAlign::Center;
            self.nodes.push(f);
            recompute_auto_layout(&mut self.nodes);
            self.selected_id = Some(id);
            self.dirty = true;
            self.status = format!("Added Horizontal Auto-Layout container #{id}");
            return id;
        }

        self.push_undo();
        let pid = self.target_container_id();
        let id = self.alloc_id();
        let accent = token_color(self.active_token_idx);
        let child_count = self.nodes.iter().filter(|n| n.parent_id == Some(pid)).count() as i32;
        let free_y = 20 + child_count * 56;

        let node = match kind {
            NodeKind::Button => UiNode {
                id,
                parent_id: Some(pid),
                name: format!("Button #{id}"),
                kind,
                x: 18, y: free_y, w: 200, h: 44,
                fill: accent,
                stroke: None,
                stroke_width: 0,
                text_color: accent.contrasting_ink(),
                text: String::from("Action Button"),
                font_size: 14,
                bold: true,
                radius: 10,
                shadow: true,
                opacity: 100,
                visible: true,
                auto_layout: AutoLayoutMode::None,
                gap: 0, pad_x: 14, pad_y: 8,
                align_items: CrossAlign::Center,
                link_target: None,
                link_back: false,
                component_tag: None,
            },
            NodeKind::Text => UiNode {
                id,
                parent_id: Some(pid),
                name: format!("Text Label #{id}"),
                kind,
                x: 18, y: free_y, w: 220, h: 28,
                fill: ColorRgba::TRANSPARENT,
                stroke: None,
                stroke_width: 0,
                text_color: ColorRgba::INK,
                text: String::from("Heading Label"),
                font_size: 16,
                bold: true,
                radius: 0,
                shadow: false,
                opacity: 100,
                visible: true,
                auto_layout: AutoLayoutMode::None,
                gap: 0, pad_x: 0, pad_y: 0,
                align_items: CrossAlign::Start,
                link_target: None,
                link_back: false,
                component_tag: None,
            },
            NodeKind::Input => UiNode {
                id,
                parent_id: Some(pid),
                name: format!("Input Field #{id}"),
                kind,
                x: 18, y: free_y, w: 260, h: 42,
                fill: ColorRgba::WHITE,
                stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
                stroke_width: 1,
                text_color: ColorRgba::from_hex(0x64748B),
                text: String::from("Enter value..."),
                font_size: 13,
                bold: false,
                radius: 10,
                shadow: false,
                opacity: 100,
                visible: true,
                auto_layout: AutoLayoutMode::None,
                gap: 0, pad_x: 12, pad_y: 8,
                align_items: CrossAlign::Start,
                link_target: None,
                link_back: false,
                component_tag: None,
            },
            NodeKind::Card => UiNode {
                id,
                parent_id: Some(pid),
                name: format!("Surface Card #{id}"),
                kind,
                x: 18, y: free_y, w: 260, h: 92,
                fill: ColorRgba::WHITE,
                stroke: Some(ColorRgba::from_hex(0xE2E8F0)),
                stroke_width: 1,
                text_color: ColorRgba::INK,
                text: String::from("Elevated Surface Card"),
                font_size: 14,
                bold: true,
                radius: 14,
                shadow: true,
                opacity: 100,
                visible: true,
                auto_layout: AutoLayoutMode::None,
                gap: 0, pad_x: 14, pad_y: 12,
                align_items: CrossAlign::Start,
                link_target: None,
                link_back: false,
                component_tag: None,
            },
            NodeKind::Avatar => UiNode {
                id,
                parent_id: Some(pid),
                name: format!("Avatar #{id}"),
                kind,
                x: 18, y: free_y, w: 40, h: 40,
                fill: accent,
                stroke: Some(ColorRgba::WHITE),
                stroke_width: 2,
                text_color: accent.contrasting_ink(),
                text: String::from("UI"),
                font_size: 13,
                bold: true,
                radius: 20,
                shadow: false,
                opacity: 100,
                visible: true,
                auto_layout: AutoLayoutMode::None,
                gap: 0, pad_x: 0, pad_y: 0,
                align_items: CrossAlign::Center,
                link_target: None,
                link_back: false,
                component_tag: None,
            },
            NodeKind::Badge | NodeKind::Frame => UiNode {
                id,
                parent_id: Some(pid),
                name: format!("Badge Pill #{id}"),
                kind: NodeKind::Badge,
                x: 18, y: free_y, w: 96, h: 26,
                fill: ColorRgba::from_hex(0x06B6D4),
                stroke: None,
                stroke_width: 0,
                text_color: ColorRgba::INK,
                text: String::from("NEW"),
                font_size: 12,
                bold: true,
                radius: 13,
                shadow: false,
                opacity: 100,
                visible: true,
                auto_layout: AutoLayoutMode::None,
                gap: 0, pad_x: 10, pad_y: 4,
                align_items: CrossAlign::Center,
                link_target: None,
                link_back: false,
                component_tag: None,
            },
        };
        self.nodes.push(node);
        recompute_auto_layout(&mut self.nodes);
        self.selected_id = Some(id);
        self.dirty = true;
        self.status = format!("Inserted {} into frame #{}", kind.name(), pid);
        id
    }

    pub fn insert_component(&mut self, comp: ComponentKind) -> u32 {
        self.push_undo();
        let pid = self.active_frame_id;
        let root_id = match comp {
            ComponentKind::PrimaryButton => {
                let id = self.alloc_id();
                self.nodes.push(UiNode {
                    id,
                    parent_id: Some(pid),
                    name: String::from("Primary CTA"),
                    kind: NodeKind::Button,
                    x: 18, y: 20, w: 354, h: 48,
                    fill: ColorRgba::from_hex(0x2563EB),
                    stroke: None,
                    stroke_width: 0,
                    text_color: ColorRgba::WHITE,
                    text: String::from("Continue ->"),
                    font_size: 15,
                    bold: true,
                    radius: 12,
                    shadow: true,
                    opacity: 100,
                    visible: true,
                    auto_layout: AutoLayoutMode::None,
                    gap: 0, pad_x: 16, pad_y: 10,
                    align_items: CrossAlign::Center,
                    link_target: None,
                    link_back: false,
                    component_tag: Some(String::from("PrimaryButton")),
                });
                id
            }
            ComponentKind::NavBar => {
                let bar_id = self.alloc_id();
                let av_id = self.alloc_id();
                let tx_id = self.alloc_id();
                let bg_id = self.alloc_id();
                let mut bar = UiNode::new_frame(bar_id, Some(pid), "Nav Bar Component", 18, 20, 354, 54);
                bar.fill = ColorRgba::from_hex(0x0F172A);
                bar.stroke = None;
                bar.stroke_width = 0;
                bar.radius = 12;
                bar.shadow = false;
                bar.auto_layout = AutoLayoutMode::Horizontal;
                bar.gap = 10;
                bar.pad_x = 12;
                bar.pad_y = 9;
                bar.align_items = CrossAlign::Center;
                bar.component_tag = Some(String::from("NavBar"));
                self.nodes.push(bar);

                self.nodes.push(UiNode {
                    id: av_id,
                    parent_id: Some(bar_id),
                    name: String::from("Nav Avatar"),
                    kind: NodeKind::Avatar,
                    x: 0, y: 0, w: 34, h: 34,
                    fill: ColorRgba::from_hex(0x2563EB),
                    stroke: None, stroke_width: 0,
                    text_color: ColorRgba::WHITE,
                    text: String::from("OS"),
                    font_size: 12, bold: true, radius: 17, shadow: false, opacity: 100, visible: true,
                    auto_layout: AutoLayoutMode::None, gap: 0, pad_x: 0, pad_y: 0,
                    align_items: CrossAlign::Center, link_target: None, link_back: false,
                    component_tag: None,
                });
                self.nodes.push(UiNode {
                    id: tx_id,
                    parent_id: Some(bar_id),
                    name: String::from("Nav Title"),
                    kind: NodeKind::Text,
                    x: 0, y: 0, w: 190, h: 24,
                    fill: ColorRgba::TRANSPARENT,
                    stroke: None, stroke_width: 0,
                    text_color: ColorRgba::WHITE,
                    text: String::from("Navigation Header"),
                    font_size: 15, bold: true, radius: 0, shadow: false, opacity: 100, visible: true,
                    auto_layout: AutoLayoutMode::None, gap: 0, pad_x: 0, pad_y: 0,
                    align_items: CrossAlign::Start, link_target: None, link_back: false,
                    component_tag: None,
                });
                self.nodes.push(UiNode {
                    id: bg_id,
                    parent_id: Some(bar_id),
                    name: String::from("Nav Badge"),
                    kind: NodeKind::Badge,
                    x: 0, y: 0, w: 64, h: 24,
                    fill: ColorRgba::from_hex(0x10B981),
                    stroke: None, stroke_width: 0,
                    text_color: ColorRgba::WHITE,
                    text: String::from("SYNC"),
                    font_size: 11, bold: true, radius: 12, shadow: false, opacity: 100, visible: true,
                    auto_layout: AutoLayoutMode::None, gap: 0, pad_x: 0, pad_y: 0,
                    align_items: CrossAlign::Center, link_target: None, link_back: false,
                    component_tag: None,
                });
                bar_id
            }
            ComponentKind::MetricCard => {
                let id = self.alloc_id();
                self.nodes.push(UiNode {
                    id,
                    parent_id: Some(pid),
                    name: String::from("Metric KPI Card"),
                    kind: NodeKind::Card,
                    x: 18, y: 20, w: 354, h: 92,
                    fill: ColorRgba::WHITE,
                    stroke: Some(ColorRgba::from_hex(0xE2E8F0)),
                    stroke_width: 1,
                    text_color: ColorRgba::INK,
                    text: String::from("Conversion: 42.8% (+6.4%)"),
                    font_size: 15,
                    bold: true,
                    radius: 14,
                    shadow: true,
                    opacity: 100,
                    visible: true,
                    auto_layout: AutoLayoutMode::None,
                    gap: 0, pad_x: 16, pad_y: 14,
                    align_items: CrossAlign::Start,
                    link_target: None,
                    link_back: false,
                    component_tag: Some(String::from("MetricCard")),
                });
                id
            }
            ComponentKind::InputGroup => {
                let grp_id = self.alloc_id();
                let lbl_id = self.alloc_id();
                let inp_id = self.alloc_id();
                let mut grp = UiNode::new_frame(grp_id, Some(pid), "Input Group", 18, 20, 354, 78);
                grp.fill = ColorRgba::TRANSPARENT;
                grp.stroke = None;
                grp.stroke_width = 0;
                grp.radius = 0;
                grp.shadow = false;
                grp.auto_layout = AutoLayoutMode::Vertical;
                grp.gap = 6;
                grp.pad_x = 0;
                grp.pad_y = 0;
                grp.align_items = CrossAlign::Stretch;
                grp.component_tag = Some(String::from("InputGroup"));
                self.nodes.push(grp);

                self.nodes.push(UiNode {
                    id: lbl_id,
                    parent_id: Some(grp_id),
                    name: String::from("Field Label"),
                    kind: NodeKind::Text,
                    x: 0, y: 0, w: 354, h: 20,
                    fill: ColorRgba::TRANSPARENT,
                    stroke: None, stroke_width: 0,
                    text_color: ColorRgba::from_hex(0x334155),
                    text: String::from("Email Address"),
                    font_size: 13, bold: true, radius: 0, shadow: false, opacity: 100, visible: true,
                    auto_layout: AutoLayoutMode::None, gap: 0, pad_x: 0, pad_y: 0,
                    align_items: CrossAlign::Start, link_target: None, link_back: false,
                    component_tag: None,
                });
                self.nodes.push(UiNode {
                    id: inp_id,
                    parent_id: Some(grp_id),
                    name: String::from("Email Input"),
                    kind: NodeKind::Input,
                    x: 0, y: 0, w: 354, h: 44,
                    fill: ColorRgba::WHITE,
                    stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
                    stroke_width: 1,
                    text_color: ColorRgba::from_hex(0x64748B),
                    text: String::from("designer@freemodos.org"),
                    font_size: 13, bold: false, radius: 10, shadow: false, opacity: 100, visible: true,
                    auto_layout: AutoLayoutMode::None, gap: 0, pad_x: 12, pad_y: 8,
                    align_items: CrossAlign::Start, link_target: None, link_back: false,
                    component_tag: None,
                });
                grp_id
            }
        };
        recompute_auto_layout(&mut self.nodes);
        self.selected_id = Some(root_id);
        self.dirty = true;
        self.status = format!("Inserted Component: {}", comp.name());
        root_id
    }

    // ========================================================================
    // Editing, Auto-Layout, Alignment, Styling, Prototype Links
    // ========================================================================

    pub fn duplicate_selected(&mut self) -> bool {
        let Some(orig) = self.selected_node().cloned() else {
            return false;
        };
        self.push_undo();
        let new_id = self.alloc_id();
        let mut copy = orig.clone();
        copy.id = new_id;
        copy.name = format!("{} Copy", orig.name);
        if copy.is_top_frame() {
            copy.x += copy.w + 60;
        } else {
            copy.x += 12;
            copy.y += 12;
        }
        self.nodes.push(copy);

        // If duplicating a Frame, clone its direct children too!
        if orig.kind == NodeKind::Frame {
            let direct_children: Vec<UiNode> = self
                .nodes
                .iter()
                .filter(|c| c.parent_id == Some(orig.id))
                .cloned()
                .collect();
            for mut ch in direct_children {
                ch.id = self.alloc_id();
                ch.parent_id = Some(new_id);
                self.nodes.push(ch);
            }
        }
        recompute_auto_layout(&mut self.nodes);
        self.select_node(Some(new_id));
        self.dirty = true;
        self.status = format!("Duplicated as #{}", new_id);
        true
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(sid) = self.selected_id else {
            return false;
        };
        // Keep at least 1 screen frame
        if self.nodes.iter().find(|n| n.id == sid).map(|n| n.is_top_frame()).unwrap_or(false)
            && self.top_frames().len() <= 1
        {
            self.status = String::from("Cannot delete the last screen frame");
            return false;
        }
        self.push_undo();
        // Collect target + all descendants iteratively
        let mut doomed: Vec<u32> = alloc::vec![sid];
        let mut i = 0usize;
        while i < doomed.len() {
            let cur = doomed[i];
            i += 1;
            for n in &self.nodes {
                if n.parent_id == Some(cur) && !doomed.contains(&n.id) {
                    doomed.push(n.id);
                }
            }
        }
        self.nodes.retain(|n| !doomed.contains(&n.id));
        // Clear dangling prototype links pointing to deleted screens
        for n in &mut self.nodes {
            if let Some(tid) = n.link_target {
                if doomed.contains(&tid) {
                    n.link_target = None;
                }
            }
        }
        self.selected_id = None;
        self.ensure_valid_frame_ids();
        recompute_auto_layout(&mut self.nodes);
        self.dirty = true;
        self.status = format!("Deleted {} node(s)", doomed.len());
        true
    }

    pub fn align_selected(&mut self, kind: AlignKind) -> bool {
        let Some(sel) = self.selected_node().cloned() else {
            return false;
        };
        let Some(pid) = sel.parent_id else {
            self.status = String::from("Select a child element inside a frame to align");
            return false;
        };
        let Some(parent) = self.nodes.iter().find(|n| n.id == pid).cloned() else {
            return false;
        };
        self.push_undo();
        // If parent uses Auto-Layout, switch parent to None for manual alignment, or update CrossAlign
        if let Some(p) = self.nodes.iter_mut().find(|n| n.id == pid) {
            if p.auto_layout != AutoLayoutMode::None {
                p.auto_layout = AutoLayoutMode::None;
            }
        }
        let pad_x = parent.pad_x.max(12);
        let pad_y = parent.pad_y.max(12);
        if let Some(n) = self.selected_node_mut() {
            match kind {
                AlignKind::Left => n.x = pad_x,
                AlignKind::CenterH => n.x = (parent.w - n.w) / 2,
                AlignKind::Right => n.x = (parent.w - pad_x - n.w).max(0),
                AlignKind::Top => n.y = pad_y,
                AlignKind::CenterV => n.y = (parent.h - n.h) / 2,
                AlignKind::Bottom => n.y = (parent.h - pad_y - n.h).max(0),
            }
        }
        self.dirty = true;
        self.status = format!("Applied {}", kind.name());
        true
    }

    /// Resolve the Frame node whose Auto-Layout should be edited (selected Frame or its parent Frame).
    pub fn active_layout_frame_id(&self) -> Option<u32> {
        if let Some(sel) = self.selected_node() {
            if sel.kind == NodeKind::Frame {
                return Some(sel.id);
            }
            if let Some(pid) = sel.parent_id {
                return Some(pid);
            }
        }
        Some(self.active_frame_id)
    }

    pub fn set_auto_layout(&mut self, mode: AutoLayoutMode) -> bool {
        let Some(fid) = self.active_layout_frame_id() else {
            return false;
        };
        self.push_undo();
        if let Some(f) = self.nodes.iter_mut().find(|n| n.id == fid && n.kind == NodeKind::Frame) {
            f.auto_layout = mode;
            if mode != AutoLayoutMode::None && f.gap == 0 {
                f.gap = 12;
            }
        }
        recompute_auto_layout(&mut self.nodes);
        self.dirty = true;
        self.status = format!("Auto-Layout: {}", mode.name());
        true
    }

    pub fn adjust_gap(&mut self, delta: i32) -> bool {
        let Some(fid) = self.active_layout_frame_id() else {
            return false;
        };
        let cur = self
            .nodes
            .iter()
            .find(|n| n.id == fid)
            .map(|f| f.gap)
            .unwrap_or(0);
        self.set_gap(cur + delta)
    }

    pub fn set_gap(&mut self, value: i32) -> bool {
        let Some(fid) = self.active_layout_frame_id() else {
            return false;
        };
        self.push_undo();
        let new_gap = value.clamp(0, 64);
        if let Some(f) = self.nodes.iter_mut().find(|n| n.id == fid) {
            f.gap = new_gap;
        }
        recompute_auto_layout(&mut self.nodes);
        self.dirty = true;
        self.status = format!("Auto-Layout Gap: {}px", new_gap);
        true
    }

    pub fn adjust_padding(&mut self, delta: i32) -> bool {
        let Some(fid) = self.active_layout_frame_id() else {
            return false;
        };
        self.push_undo();
        let mut new_pad = 0;
        if let Some(f) = self.nodes.iter_mut().find(|n| n.id == fid) {
            f.pad_x = (f.pad_x + delta).clamp(0, 64);
            f.pad_y = (f.pad_y + delta).clamp(0, 64);
            new_pad = f.pad_x;
        }
        recompute_auto_layout(&mut self.nodes);
        self.dirty = true;
        self.status = format!("Auto-Layout Padding: {}px", new_pad);
        true
    }

    pub fn set_padding(&mut self, value: i32) -> bool {
        let Some(fid) = self.active_layout_frame_id() else {
            return false;
        };
        self.push_undo();
        let new_pad = value.clamp(0, 64);
        if let Some(f) = self.nodes.iter_mut().find(|n| n.id == fid) {
            f.pad_x = new_pad;
            f.pad_y = new_pad;
        }
        recompute_auto_layout(&mut self.nodes);
        self.dirty = true;
        self.status = format!("Auto-Layout Padding: {}px", new_pad);
        true
    }

    pub fn adjust_radius(&mut self, delta: i32) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        let cur = self
            .nodes
            .iter()
            .find(|x| x.id == id)
            .map(|n| n.radius as i32)
            .unwrap_or(0);
        self.set_radius(cur + delta)
    }

    pub fn set_radius(&mut self, value: i32) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.push_undo();
        let nr = value.clamp(0, 48) as u16;
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.radius = nr;
        }
        self.dirty = true;
        self.status = format!("Corner Radius: {}px", nr);
        true
    }

    pub fn resize_selected(&mut self, new_w: Option<i32>, new_h: Option<i32>) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.push_undo();
        let mut out_dims = (0, 0);
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            if let Some(w) = new_w {
                n.w = w.clamp(16, 2400);
            }
            if let Some(h) = new_h {
                n.h = h.clamp(16, 2400);
            }
            out_dims = (n.w, n.h);
        }
        recompute_auto_layout(&mut self.nodes);
        self.dirty = true;
        self.status = format!("Resized #{} to {}x{}", id, out_dims.0, out_dims.1);
        true
    }

    pub fn set_zoom_pct(&mut self, pct: i32) {
        let clamped = pct.clamp(20, 200);
        self.fit_mode = false;
        self.zoom = (clamped as f32) / 100.0;
        self.status = format!("Zoom: {}%", clamped);
    }

    pub fn pan_by(&mut self, dx: i32, dy: i32) {
        self.fit_mode = false;
        self.pan_x = (self.pan_x + dx as f32).clamp(-1200.0, 1200.0);
        self.pan_y = (self.pan_y + dy as f32).clamp(-1200.0, 1200.0);
        self.status = format!("Pan: ({}, {})", self.pan_x as i32, self.pan_y as i32);
    }

    pub fn clamp_layer_scroll(&mut self) {
        let total = self.inspector_layer_ids().len();
        let max_scroll = total.saturating_sub(crate::layout::MAX_VISIBLE_LAYERS);
        if self.layer_scroll > max_scroll {
            self.layer_scroll = max_scroll;
        }
    }

    pub fn toggle_shadow(&mut self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.push_undo();
        let mut on = false;
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.shadow = !n.shadow;
            on = n.shadow;
        }
        self.dirty = true;
        self.status = String::from(if on { "Drop Shadow ON" } else { "Drop Shadow OFF" });
        true
    }

    pub fn toggle_bold(&mut self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.push_undo();
        let mut on = false;
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.bold = !n.bold;
            on = n.bold;
        }
        self.dirty = true;
        self.status = String::from(if on { "Font Weight: Bold" } else { "Font Weight: Regular" });
        true
    }

    pub fn apply_color_token(&mut self, idx: usize) {
        self.active_token_idx = idx % crate::model::TOKEN_COUNT;
        let col = token_color(self.active_token_idx);
        let tname = token_name(self.active_token_idx);
        if let Some(id) = self.selected_id {
            self.push_undo();
            if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
                if n.kind == NodeKind::Text {
                    n.text_color = col;
                } else {
                    n.fill = col;
                    if matches!(n.kind, NodeKind::Button | NodeKind::Badge | NodeKind::Avatar | NodeKind::Card) {
                        n.text_color = col.contrasting_ink();
                    }
                }
            }
            self.dirty = true;
            self.status = format!("Applied Token: {tname} ({})", col.to_hex_string());
        } else {
            self.status = format!("Selected Token: {tname} ({})", col.to_hex_string());
        }
    }

    pub fn set_selected_text(&mut self, text: &str) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.text = String::from(text);
            self.dirty = true;
            self.status = format!("Updated text on {}", n.name);
            return true;
        }
        false
    }

    pub fn nudge_selected(&mut self, dx: i32, dy: i32) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.push_undo();
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.x += dx;
            n.y += dy;
            self.dirty = true;
            return true;
        }
        false
    }

    // ========================================================================
    // Prototype Link Editing & Interactive Preview Navigation
    // ========================================================================

    pub fn set_link_target(&mut self, target_frame: Option<u32>) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        if self.nodes.iter().find(|n| n.id == id).map(|n| n.is_top_frame()).unwrap_or(false) {
            self.status = String::from("Select a button or element inside a frame to add a flow link");
            return false;
        }
        self.push_undo();
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.link_target = target_frame;
            if target_frame.is_some() {
                n.link_back = false;
            }
        }
        self.dirty = true;
        self.status = match target_frame {
            Some(tid) => format!("Linked hotspot -> {}", self.node_name(tid)),
            None => String::from("Cleared prototype link"),
        };
        true
    }

    pub fn cycle_link_target(&mut self) -> bool {
        let Some(sel) = self.selected_node().cloned() else {
            return false;
        };
        if sel.is_top_frame() {
            self.status = String::from("Select an element inside a screen to link");
            return false;
        }
        let own_frame = root_frame_of(&self.nodes, sel.id);
        let candidates: Vec<u32> = self
            .top_frames()
            .into_iter()
            .map(|f| f.id)
            .filter(|&fid| Some(fid) != own_frame)
            .collect();
        if candidates.is_empty() {
            self.status = String::from("Add another screen frame to create prototype links");
            return false;
        }
        let next = match sel.link_target {
            None => Some(candidates[0]),
            Some(cur) => {
                if let Some(pos) = candidates.iter().position(|&id| id == cur) {
                    if pos + 1 < candidates.len() {
                        Some(candidates[pos + 1])
                    } else {
                        None
                    }
                } else {
                    Some(candidates[0])
                }
            }
        };
        self.set_link_target(next)
    }

    pub fn toggle_link_back(&mut self) -> bool {
        let Some(id) = self.selected_id else {
            return false;
        };
        self.push_undo();
        let mut on = false;
        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == id) {
            n.link_back = !n.link_back;
            on = n.link_back;
        }
        self.dirty = true;
        self.status = String::from(if on {
            "Hotspot action: History Back"
        } else {
            "Hotspot Back action OFF"
        });
        true
    }

    pub fn toggle_preview_mode(&mut self) {
        self.focus = FocusField::None;
        match self.mode {
            StudioMode::Design => {
                self.mode = StudioMode::Prototype;
                self.preview_frame_id = self.active_frame_id;
                self.preview_history.clear();
                let name = self.node_name(self.preview_frame_id);
                self.status = format!("PROTOTYPE PREVIEW: {name} — click hotspots to navigate");
            }
            StudioMode::Prototype => {
                self.mode = StudioMode::Design;
                self.status = String::from("Design Mode — edit frames, Auto-Layout & prototype arrows");
            }
        }
    }

    pub fn preview_go_frame(&mut self, target_id: u32, push_history: bool) -> bool {
        if !self.nodes.iter().any(|n| n.id == target_id && n.is_top_frame()) {
            return false;
        }
        if push_history && self.preview_frame_id != target_id {
            self.preview_history.push(self.preview_frame_id);
        }
        self.preview_frame_id = target_id;
        self.active_frame_id = target_id;
        let name = self.node_name(target_id);
        self.status = format!("Navigated -> {name} (history: {})", self.preview_history.len());
        true
    }

    pub fn preview_go_back(&mut self) -> bool {
        if let Some(prev) = self.preview_history.pop() {
            self.preview_frame_id = prev;
            self.active_frame_id = prev;
            let name = self.node_name(prev);
            self.status = format!("Back <- {name} (history: {})", self.preview_history.len());
            true
        } else {
            self.status = String::from("Already at start screen");
            false
        }
    }

    /// Execute a hotspot click on `node_id` in Prototype Preview Mode.
    pub fn trigger_hotspot(&mut self, node_id: u32) -> bool {
        let Some(node) = self.nodes.iter().find(|n| n.id == node_id).cloned() else {
            return false;
        };
        if node.link_back {
            if self.preview_go_back() {
                return true;
            }
            if let Some(fallback) = node.link_target {
                return self.preview_go_frame(fallback, false);
            }
            return false;
        }
        if let Some(tid) = node.link_target {
            return self.preview_go_frame(tid, true);
        }
        false
    }

    // ========================================================================
    // Canvas Hit-Testing & Pointer Interaction
    // ========================================================================

    pub fn zoom_in(&mut self) {
        self.fit_mode = false;
        self.zoom = (self.zoom * 1.2).clamp(0.2, 2.0);
        self.status = format!("Zoom: {}%", (self.zoom * 100.0) as i32);
    }

    pub fn zoom_out(&mut self) {
        self.fit_mode = false;
        self.zoom = (self.zoom / 1.2).clamp(0.2, 2.0);
        self.status = format!("Zoom: {}%", (self.zoom * 100.0) as i32);
    }

    pub fn zoom_fit(&mut self) {
        self.fit_mode = true;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
        self.status = String::from("Zoom: Fit All Screens");
    }

    /// Hit-test canvas coordinates `(cx, cy)` against visible nodes (deepest child first).
    pub fn hit_test_design(&self, cx: i32, cy: i32) -> Option<u32> {
        // Iterate in reverse order (later children painted on top) and prefer deeper nodes
        let mut best: Option<(usize, u32)> = None;
        for n in self.nodes.iter().rev() {
            if !n.visible {
                continue;
            }
            let Some(wr) = node_world_rect(&self.nodes, n.id) else {
                continue;
            };
            if wr.contains(cx, cy) {
                let depth = self.node_depth(n.id);
                if best.map(|(bd, _)| depth > bd).unwrap_or(true) {
                    best = Some((depth, n.id));
                }
            }
        }
        best.map(|(_, id)| id)
    }

    /// Hit-test inside the active Prototype Preview screen for any hotspot element.
    pub fn hit_test_preview_hotspot(&self, cx: i32, cy: i32) -> Option<u32> {
        for n in self.nodes.iter().rev() {
            if !n.visible || !n.is_hotspot() {
                continue;
            }
            if root_frame_of(&self.nodes, n.id) != Some(self.preview_frame_id) {
                continue;
            }
            if let Some(wr) = node_world_rect(&self.nodes, n.id) {
                if wr.contains(cx, cy) {
                    return Some(n.id);
                }
            }
        }
        None
    }

    fn node_depth(&self, id: u32) -> usize {
        let mut d = 0usize;
        let mut cur = id;
        for _ in 0..16 {
            let Some(n) = self.nodes.iter().find(|x| x.id == cur) else { break };
            match n.parent_id {
                Some(pid) => {
                    d += 1;
                    cur = pid;
                }
                None => break,
            }
        }
        d
    }

    pub fn begin_canvas_press(&mut self, cx: f32, cy: f32) {
        self.focus = FocusField::None;
        let cxi = libm::roundf(cx) as i32;
        let cyi = libm::roundf(cy) as i32;

        if self.mode == StudioMode::Prototype {
            if let Some(hid) = self.hit_test_preview_hotspot(cxi, cyi) {
                self.trigger_hotspot(hid);
            } else {
                self.status = String::from("Click a linked button (cyan hover) to navigate");
            }
            return;
        }

        // If an insertion tool is active, insert immediately into clicked frame (or active frame)
        if let Some(nk) = self.tool.to_node_kind() {
            if let Some(hit_id) = self.hit_test_design(cxi, cyi) {
                if let Some(rf) = root_frame_of(&self.nodes, hit_id) {
                    self.active_frame_id = rf;
                    self.selected_id = Some(hit_id);
                }
            }
            self.add_element(nk);
            self.tool = ToolKind::Select;
            return;
        }

        if let Some(hit_id) = self.hit_test_design(cxi, cyi) {
            self.select_node(Some(hit_id));
            if let Some(n) = self.nodes.iter().find(|x| x.id == hit_id) {
                self.drag = Some(DragState {
                    node_id: hit_id,
                    start_cx: cx,
                    start_cy: cy,
                    orig_x: n.x,
                    orig_y: n.y,
                    pushed_undo: false,
                });
                self.status = format!("Selected {} ({})", n.name, n.kind.name());
            }
        } else {
            self.selected_id = None;
            self.drag = None;
            self.status = String::from("Canvas deselected");
        }
    }

    pub fn update_canvas_drag(&mut self, cx: f32, cy: f32) -> bool {
        let Some(mut dr) = self.drag else {
            return false;
        };
        let dx = libm::roundf(cx - dr.start_cx) as i32;
        let dy = libm::roundf(cy - dr.start_cy) as i32;
        if dx.abs() < 2 && dy.abs() < 2 {
            return false;
        }
        if !dr.pushed_undo {
            self.push_undo();
            dr.pushed_undo = true;
            self.drag = Some(dr);
        }
        // Check whether parent uses Auto-Layout
        let parent_auto = self
            .nodes
            .iter()
            .find(|n| n.id == dr.node_id)
            .and_then(|n| n.parent_id)
            .and_then(|pid| self.nodes.iter().find(|p| p.id == pid))
            .map(|p| p.auto_layout != AutoLayoutMode::None)
            .unwrap_or(false);

        if parent_auto {
            return false;
        }

        if let Some(n) = self.nodes.iter_mut().find(|x| x.id == dr.node_id) {
            n.x = dr.orig_x + dx;
            n.y = dr.orig_y + dy;
            self.dirty = true;
            return true;
        }
        false
    }

    pub fn finish_canvas_drag(&mut self) -> bool {
        let had = self.drag.take().is_some();
        had
    }

    // ========================================================================
    // Persistence & Real Exports (`.fig.json`, `.html`, `.svg`, `.png`)
    // ========================================================================

    pub fn normalized_json_path(&self) -> String {
        let t = self.file_path.trim();
        let base = if t.is_empty() { "/home/app_proto.fig.json" } else { t };
        if base.ends_with(".fig.json") || base.ends_with(".json") {
            String::from(base)
        } else {
            format!("{base}.fig.json")
        }
    }

    fn export_path_with_ext(&self, ext: &str) -> String {
        let p = self.normalized_json_path();
        let stem = p
            .strip_suffix(".fig.json")
            .or_else(|| p.strip_suffix(".json"))
            .unwrap_or(&p);
        format!("{stem}.{ext}")
    }

    pub fn serialize_json(&self) -> String {
        export_project_json(&self.title, self.canvas_dark, self.active_frame_id, &self.nodes)
    }

    pub fn serialize_html(&self) -> String {
        export_html(&self.title, &self.nodes)
    }

    pub fn serialize_svg(&self) -> String {
        export_svg(&self.title, &self.nodes, self.show_flows)
    }

    pub fn render_png(&self) -> Option<Vec<u8>> {
        render_png_bytes(&self.nodes, self.canvas_dark, self.show_flows)
    }

    pub fn load_json_str(&mut self, raw: &str, label: &str) -> Result<(), String> {
        let parsed = import_project_json(raw)?;
        self.push_undo();
        let max_id = parsed.nodes.iter().map(|n| n.id).max().unwrap_or(1);
        self.title = parsed.title;
        self.canvas_dark = parsed.canvas_dark;
        self.nodes = parsed.nodes;
        self.next_id = max_id + 1;
        self.active_frame_id = parsed.active_frame_id;
        self.preview_frame_id = parsed.active_frame_id;
        self.preview_history.clear();
        self.selected_id = Some(self.active_frame_id);
        self.ensure_valid_frame_ids();
        self.fit_mode = true;
        self.dirty = false;
        self.status = format!("Loaded {label} ({} nodes)", self.nodes.len());
        Ok(())
    }

    pub fn save_json_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.normalized_json_path();
        let json = self.serialize_json();
        if let Err(e) = fs.write_file(&path, json.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "json.save", &path, &e);
            return Err(e);
        }
        self.file_path = path.clone();
        self.dirty = false;
        self.refresh_home_files(fs);
        self.status = format!("Saved {} ({} B)", path, json.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "json.save",
            &path,
            &format!("{}B {} nodes", json.len(), self.nodes.len()),
        );
        Ok(path)
    }

    pub fn load_json_from_fs(&mut self, fs: &dyn FsBackend, path: &str) -> Result<(), String> {
        let bytes = match fs.read_file(path, 2 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "json.load", path, &e);
                return Err(e);
            }
        };
        let txt = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                let msg = String::from("Invalid UTF-8 in project");
                self.sem_log.log_error(now_ms(), 0, "json.load", path, &msg);
                return Err(msg);
            }
        };
        self.file_path = String::from(path);
        match self.load_json_str(txt, path) {
            Ok(()) => {
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "json.load",
                    path,
                    &format!("{}B {} nodes", bytes.len(), self.nodes.len()),
                );
                Ok(())
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "json.load", path, &e);
                Err(e)
            }
        }
    }

    pub fn export_html_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path_with_ext("html");
        let html = self.serialize_html();
        if let Err(e) = fs.write_file(&path, html.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "export.html", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported HTML+CSS -> {} ({} B)", path, html.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.html",
            &path,
            &format!("{}B", html.len()),
        );
        Ok(path)
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path_with_ext("svg");
        let svg = self.serialize_svg();
        if let Err(e) = fs.write_file(&path, svg.as_bytes()) {
            self.sem_log.log_error(now_ms(), 0, "export.svg", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported SVG 1.1 -> {} ({} B)", path, svg.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.svg",
            &path,
            &format!("{}B", svg.len()),
        );
        Ok(path)
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.export_path_with_ext("png");
        let png = match self.render_png() {
            Some(p) => p,
            None => {
                let msg = String::from("PNG render failed");
                self.sem_log.log_error(now_ms(), 0, "export.png", &path, &msg);
                return Err(msg);
            }
        };
        if let Err(e) = fs.write_file(&path, &png) {
            self.sem_log.log_error(now_ms(), 0, "export.png", &path, &e);
            return Err(e);
        }
        self.status = format!("Exported PNG -> {} ({} B)", path, png.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            &path,
            &format!("{}B", png.len()),
        );
        Ok(path)
    }

    pub fn refresh_home_files(&mut self, fs: &dyn FsBackend) {
        self.home_files.clear();
        if let Ok(list) = fs.list_dir("/home") {
            for ent in list {
                if !ent.is_dir && ent.name.ends_with(".json") {
                    self.home_files.push(format!("/home/{}", ent.name));
                }
            }
            self.home_files.sort();
        }
    }

    /// Build ordered list of visible inspector layer entries for the Design tab:
    /// All top-level frames plus direct/nested children of `active_frame_id`.
    pub fn inspector_layer_ids(&self) -> Vec<(u32, usize)> {
        let mut out = Vec::new();
        for f in self.top_frames() {
            out.push((f.id, 0));
            if f.id == self.active_frame_id {
                for c in self.nodes.iter().filter(|n| n.parent_id == Some(f.id)) {
                    out.push((c.id, 1));
                    if c.kind == NodeKind::Frame {
                        for gc in self.nodes.iter().filter(|n| n.parent_id == Some(c.id)) {
                            out.push((gc.id, 2));
                        }
                    }
                }
            }
        }
        out
    }
}
