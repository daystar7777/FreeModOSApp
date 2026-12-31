//! Visual Node-Graph data model, curated PBR presets, cycle-safe DAG wiring,
//! auto-layout, and 16-level Undo/Redo for MaterialStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

pub const MAX_NODES_GRAPH: usize = 24;
pub const MAX_UNDO: usize = 16;

pub const NODE_W: i32 = 104;
pub const NODE_H: i32 = 52;
pub const OUTPUT_NODE_H: i32 = 108;
pub const HINT_RESERVE_H: i32 = 26;

pub const GRAPH_W: i32 = 478;
pub const GRAPH_H: i32 = 308;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinType {
    Scalar,
    Color,
    Normal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeCategory {
    Generator,
    Filter,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    // Generators (7)
    PerlinFbm,
    Voronoi,
    BrickWall,
    CheckerTiles,
    WoodGrain,
    MarbleVeins,
    Gradient,
    // Filters & Combiners (6)
    Blend,
    Levels,
    BoxBlur,
    Invert,
    ColorRamp,
    HeightToNormal,
    // Sink (1)
    PbrOutput,
}

impl NodeKind {
    pub const GENERATORS: [NodeKind; 7] = [
        NodeKind::PerlinFbm,
        NodeKind::Voronoi,
        NodeKind::BrickWall,
        NodeKind::CheckerTiles,
        NodeKind::WoodGrain,
        NodeKind::MarbleVeins,
        NodeKind::Gradient,
    ];

    pub const FILTERS: [NodeKind; 6] = [
        NodeKind::Blend,
        NodeKind::Levels,
        NodeKind::BoxBlur,
        NodeKind::Invert,
        NodeKind::ColorRamp,
        NodeKind::HeightToNormal,
    ];

    pub fn category(self) -> NodeCategory {
        match self {
            NodeKind::PerlinFbm
            | NodeKind::Voronoi
            | NodeKind::BrickWall
            | NodeKind::CheckerTiles
            | NodeKind::WoodGrain
            | NodeKind::MarbleVeins
            | NodeKind::Gradient => NodeCategory::Generator,
            NodeKind::Blend
            | NodeKind::Levels
            | NodeKind::BoxBlur
            | NodeKind::Invert
            | NodeKind::ColorRamp
            | NodeKind::HeightToNormal => NodeCategory::Filter,
            NodeKind::PbrOutput => NodeCategory::Output,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            NodeKind::PerlinFbm => "Perlin FBM",
            NodeKind::Voronoi => "Voronoi",
            NodeKind::BrickWall => "Brick Wall",
            NodeKind::CheckerTiles => "Checker/Tiles",
            NodeKind::WoodGrain => "Wood Grain",
            NodeKind::MarbleVeins => "Marble Veins",
            NodeKind::Gradient => "Gradient",
            NodeKind::Blend => "Blend",
            NodeKind::Levels => "Levels",
            NodeKind::BoxBlur => "Box Blur",
            NodeKind::Invert => "Invert",
            NodeKind::ColorRamp => "ColorRamp",
            NodeKind::HeightToNormal => "Height->Normal",
            NodeKind::PbrOutput => "PBR Output",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            NodeKind::PerlinFbm => "Perlin FBM",
            NodeKind::Voronoi => "Voronoi",
            NodeKind::BrickWall => "Brick Wall",
            NodeKind::CheckerTiles => "Checker",
            NodeKind::WoodGrain => "Wood Grain",
            NodeKind::MarbleVeins => "Marble",
            NodeKind::Gradient => "Gradient",
            NodeKind::Blend => "Blend",
            NodeKind::Levels => "Levels",
            NodeKind::BoxBlur => "Box Blur",
            NodeKind::Invert => "Invert",
            NodeKind::ColorRamp => "ColorRamp",
            NodeKind::HeightToNormal => "To Normal",
            NodeKind::PbrOutput => "PBR Output",
        }
    }

    pub fn serialize_id(self) -> &'static str {
        match self {
            NodeKind::PerlinFbm => "PerlinFbm",
            NodeKind::Voronoi => "Voronoi",
            NodeKind::BrickWall => "BrickWall",
            NodeKind::CheckerTiles => "CheckerTiles",
            NodeKind::WoodGrain => "WoodGrain",
            NodeKind::MarbleVeins => "MarbleVeins",
            NodeKind::Gradient => "Gradient",
            NodeKind::Blend => "Blend",
            NodeKind::Levels => "Levels",
            NodeKind::BoxBlur => "BoxBlur",
            NodeKind::Invert => "Invert",
            NodeKind::ColorRamp => "ColorRamp",
            NodeKind::HeightToNormal => "HeightToNormal",
            NodeKind::PbrOutput => "PbrOutput",
        }
    }

    pub fn from_serialize_id(s: &str) -> Option<Self> {
        match s {
            "PerlinFbm" => Some(NodeKind::PerlinFbm),
            "Voronoi" => Some(NodeKind::Voronoi),
            "BrickWall" => Some(NodeKind::BrickWall),
            "CheckerTiles" => Some(NodeKind::CheckerTiles),
            "WoodGrain" => Some(NodeKind::WoodGrain),
            "MarbleVeins" => Some(NodeKind::MarbleVeins),
            "Gradient" => Some(NodeKind::Gradient),
            "Blend" => Some(NodeKind::Blend),
            "Levels" => Some(NodeKind::Levels),
            "BoxBlur" => Some(NodeKind::BoxBlur),
            "Invert" => Some(NodeKind::Invert),
            "ColorRamp" => Some(NodeKind::ColorRamp),
            "HeightToNormal" => Some(NodeKind::HeightToNormal),
            "PbrOutput" => Some(NodeKind::PbrOutput),
            _ => None,
        }
    }

    pub fn input_pins(self) -> &'static [(&'static str, PinType)] {
        match self {
            NodeKind::PerlinFbm
            | NodeKind::Voronoi
            | NodeKind::BrickWall
            | NodeKind::CheckerTiles
            | NodeKind::WoodGrain
            | NodeKind::MarbleVeins
            | NodeKind::Gradient => &[],
            NodeKind::Blend => &[("A", PinType::Scalar), ("B", PinType::Scalar)],
            NodeKind::Levels => &[("In", PinType::Scalar)],
            NodeKind::BoxBlur => &[("In", PinType::Scalar)],
            NodeKind::Invert => &[("In", PinType::Scalar)],
            NodeKind::ColorRamp => &[("Fac", PinType::Scalar)],
            NodeKind::HeightToNormal => &[("Hgt", PinType::Scalar)],
            NodeKind::PbrOutput => &[
                ("Alb", PinType::Color),
                ("Rgh", PinType::Scalar),
                ("Met", PinType::Scalar),
                ("Nrm", PinType::Normal),
                ("Hgt", PinType::Scalar),
            ],
        }
    }

    pub fn output_pin(self) -> Option<(&'static str, PinType)> {
        match self {
            NodeKind::PbrOutput => None,
            NodeKind::ColorRamp => Some(("RGB", PinType::Color)),
            NodeKind::HeightToNormal => Some(("Nrm", PinType::Normal)),
            _ => Some(("Out", PinType::Scalar)),
        }
    }

    pub fn height(self) -> i32 {
        if self == NodeKind::PbrOutput {
            OUTPUT_NODE_H
        } else {
            NODE_H
        }
    }

    pub fn mode_count(self) -> u8 {
        match self {
            NodeKind::Blend => 4,       // Mix, Multiply, Add, Screen
            NodeKind::Voronoi => 3,     // F1, F2-F1 Edges, Invert F1
            NodeKind::CheckerTiles => 3,// Checker, Carbon Weave, Grout Tiles
            NodeKind::Gradient => 4,    // Linear X, Linear Y, Radial, Diamond
            NodeKind::PerlinFbm => 2,   // Classic, Ridged
            _ => 1,
        }
    }

    pub fn mode_label(self, mode: u8) -> &'static str {
        match self {
            NodeKind::Blend => match mode % 4 {
                0 => "Mix",
                1 => "Multiply",
                2 => "Add",
                _ => "Screen",
            },
            NodeKind::Voronoi => match mode % 3 {
                0 => "Cells F1",
                1 => "Edges F2-F1",
                _ => "Domes",
            },
            NodeKind::CheckerTiles => match mode % 3 {
                0 => "Checker",
                1 => "Twill Weave",
                _ => "Grout Tiles",
            },
            NodeKind::Gradient => match mode % 4 {
                0 => "Linear X",
                1 => "Linear Y",
                2 => "Radial",
                _ => "Diamond",
            },
            NodeKind::PerlinFbm => match mode % 2 {
                0 => "Smooth FBM",
                _ => "Ridged FBM",
            },
            _ => "Standard",
        }
    }
}

/// Curated 3-stop Albedo palettes for `ColorRamp` nodes.
pub const COLOR_PALETTES: [(&str, u32, u32, u32); 8] = [
    ("Terracotta Brick", 0xB8B0A6, 0x8F3524, 0xC65539),
    ("Brushed Steel", 0x8C96A4, 0xBDC6D2, 0xE2E8F0),
    ("Oak Wood", 0x4E2E18, 0x8B5A32, 0xC6935E),
    ("Carrara Marble", 0x5E6570, 0xDCE0E6, 0xF7F8FA),
    ("Carbon Fiber", 0x12161E, 0x262D3A, 0x4B5568),
    ("Sci-Fi Armor", 0x16B8D8, 0x2A3446, 0x62728A),
    ("Mossy Stone", 0x3A4634, 0x636E5E, 0x99A192),
    ("Brushed Gold", 0x7A571A, 0xC89B3C, 0xF5D782),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamField {
    Scale,
    Octaves,
    Seed,
    Contrast,
    Roughness,
    Metallic,
    NormalStrength,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeParams {
    pub scale: i32,           // 1..=32
    pub octaves: i32,         // 1..=6
    pub seed: i32,            // 0..=999
    pub contrast: i32,        // 0..=200 (50=neutral on Levels/Generators, factor % on Blend)
    pub roughness: i32,       // 0..=100 (persistence / mortar / PBR fallback roughness / Levels bright)
    pub metallic: i32,        // 0..=100 (PBR fallback metallic / anisotropic stretch)
    pub normal_strength: i32, // 5..=200 (Sobel normal multiplier * 0.1 / PBR output scale)
    pub mode: u8,
    pub color_a: u32,         // 0xRRGGBB
    pub color_b: u32,
    pub color_c: u32,
}

impl NodeParams {
    pub fn default_for(kind: NodeKind) -> Self {
        let mut p = Self {
            scale: 4,
            octaves: 4,
            seed: 42,
            contrast: 55,
            roughness: 50,
            metallic: 0,
            normal_strength: 50,
            mode: 0,
            color_a: COLOR_PALETTES[0].1,
            color_b: COLOR_PALETTES[0].2,
            color_c: COLOR_PALETTES[0].3,
        };
        match kind {
            NodeKind::PerlinFbm => {
                p.scale = 4;
                p.octaves = 4;
                p.roughness = 55;
                p.contrast = 60;
            }
            NodeKind::Voronoi => {
                p.scale = 5;
                p.mode = 1;
                p.contrast = 70;
            }
            NodeKind::BrickWall => {
                p.scale = 4;
                p.roughness = 12; // mortar width
                p.contrast = 75;  // bevel sharpness
            }
            NodeKind::CheckerTiles => {
                p.scale = 4;
                p.contrast = 80;
            }
            NodeKind::WoodGrain => {
                p.scale = 6;
                p.octaves = 4;
                p.contrast = 65;
            }
            NodeKind::MarbleVeins => {
                p.scale = 3;
                p.octaves = 5;
                p.contrast = 80;
            }
            NodeKind::Gradient => {
                p.scale = 1;
                p.mode = 2; // Radial
                p.contrast = 50;
            }
            NodeKind::Blend => {
                p.mode = 1; // Multiply
                p.contrast = 50; // mix factor %
            }
            NodeKind::Levels => {
                p.contrast = 60;
                p.roughness = 50; // brightness center
            }
            NodeKind::BoxBlur => {
                p.scale = 2; // blur radius 1..6
            }
            NodeKind::Invert => {}
            NodeKind::ColorRamp => {
                p.contrast = 55;
            }
            NodeKind::HeightToNormal => {
                p.normal_strength = 60;
            }
            NodeKind::PbrOutput => {
                p.roughness = 50;
                p.metallic = 0;
                p.normal_strength = 50; // 1.0x multiplier
                p.contrast = 50;
            }
        }
        p
    }

    pub fn step(&mut self, field: ParamField, delta: i32) {
        match field {
            ParamField::Scale => self.scale = (self.scale + delta).clamp(1, 32),
            ParamField::Octaves => self.octaves = (self.octaves + delta).clamp(1, 6),
            ParamField::Seed => self.seed = (self.seed + delta).rem_euclid(1000),
            ParamField::Contrast => self.contrast = (self.contrast + delta).clamp(0, 200),
            ParamField::Roughness => self.roughness = (self.roughness + delta).clamp(0, 100),
            ParamField::Metallic => self.metallic = (self.metallic + delta).clamp(0, 100),
            ParamField::NormalStrength => {
                self.normal_strength = (self.normal_strength + delta).clamp(5, 200);
            }
        }
    }

    pub fn get(&self, field: ParamField) -> i32 {
        match field {
            ParamField::Scale => self.scale,
            ParamField::Octaves => self.octaves,
            ParamField::Seed => self.seed,
            ParamField::Contrast => self.contrast,
            ParamField::Roughness => self.roughness,
            ParamField::Metallic => self.metallic,
            ParamField::NormalStrength => self.normal_strength,
        }
    }

    pub fn set(&mut self, field: ParamField, val: i32) {
        match field {
            ParamField::Scale => self.scale = val.clamp(1, 32),
            ParamField::Octaves => self.octaves = val.clamp(1, 6),
            ParamField::Seed => self.seed = val.rem_euclid(1000),
            ParamField::Contrast => self.contrast = val.clamp(0, 200),
            ParamField::Roughness => self.roughness = val.clamp(0, 100),
            ParamField::Metallic => self.metallic = val.clamp(0, 100),
            ParamField::NormalStrength => self.normal_strength = val.clamp(5, 200),
        }
    }

    pub fn cycle_palette(&mut self) -> &'static str {
        let cur = COLOR_PALETTES
            .iter()
            .position(|p| p.1 == self.color_a && p.2 == self.color_b && p.3 == self.color_c)
            .map(|i| (i + 1) % COLOR_PALETTES.len())
            .unwrap_or(0);
        self.set_palette(cur)
    }

    pub fn set_palette(&mut self, idx: usize) -> &'static str {
        let pal = COLOR_PALETTES[idx % COLOR_PALETTES.len()];
        self.color_a = pal.1;
        self.color_b = pal.2;
        self.color_c = pal.3;
        pal.0
    }

    pub fn apply_palette(&mut self, idx: usize) {
        let pal = COLOR_PALETTES[idx % COLOR_PALETTES.len()];
        self.color_a = pal.1;
        self.color_b = pal.2;
        self.color_c = pal.3;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNode {
    pub id: u32,
    pub kind: NodeKind,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub params: NodeParams,
}

impl GraphNode {
    pub fn input_pin_pos(&self, pin_idx: usize) -> (i32, i32) {
        let pins = self.kind.input_pins();
        let n = pins.len().max(1) as i32;
        let h = self.kind.height();
        let header_h = 18;
        let py = if n >= 4 {
            let first = header_h + 10;
            let last = h - 16;
            self.y + first + ((pin_idx as i32) * (last - first)) / (n - 1)
        } else {
            let body_h = h - header_h;
            self.y + header_h + ((pin_idx as i32 * 2 + 1) * body_h) / (n * 2)
        };
        (self.x, py)
    }

    pub fn output_pin_pos(&self) -> (i32, i32) {
        let h = self.kind.height();
        let header_h = 18;
        (self.x + NODE_W, self.y + header_h + (h - header_h) / 2)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphEdge {
    pub from_node: u32,
    pub from_pin: u8,
    pub to_node: u32,
    pub to_pin: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresetKind {
    BrushedSteel,
    RedBrickWall,
    OakWoodPlanks,
    CarraraMarble,
    CarbonFiberWeave,
    SciFiVoronoiArmor,
}

impl PresetKind {
    pub const ALL: [PresetKind; 6] = [
        PresetKind::BrushedSteel,
        PresetKind::RedBrickWall,
        PresetKind::OakWoodPlanks,
        PresetKind::CarraraMarble,
        PresetKind::CarbonFiberWeave,
        PresetKind::SciFiVoronoiArmor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PresetKind::BrushedSteel => "Brushed Steel",
            PresetKind::RedBrickWall => "Red Brick Wall",
            PresetKind::OakWoodPlanks => "Oak Wood Planks",
            PresetKind::CarraraMarble => "Carrara Marble",
            PresetKind::CarbonFiberWeave => "Carbon Fiber Weave",
            PresetKind::SciFiVoronoiArmor => "Sci-Fi Voronoi Armor",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            PresetKind::BrushedSteel => "Brushed Steel",
            PresetKind::RedBrickWall => "Red Brick Wall",
            PresetKind::OakWoodPlanks => "Oak Planks",
            PresetKind::CarraraMarble => "Carrara Marble",
            PresetKind::CarbonFiberWeave => "Carbon Fiber",
            PresetKind::SciFiVoronoiArmor => "Sci-Fi Armor",
        }
    }

    pub fn default_stem(self) -> &'static str {
        match self {
            PresetKind::BrushedSteel => "brushed_steel",
            PresetKind::RedBrickWall => "brick",
            PresetKind::OakWoodPlanks => "oak_planks",
            PresetKind::CarraraMarble => "carrara_marble",
            PresetKind::CarbonFiberWeave => "carbon_fiber",
            PresetKind::SciFiVoronoiArmor => "scifi_armor",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaterialGraph {
    pub name: String,
    pub preset_label: String,
    pub map_size: u32, // 128 or 256
    pub next_node_id: u32,
    pub selected_node: u32,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

impl MaterialGraph {
    pub fn from_preset(preset: PresetKind) -> Self {
        match preset {
            PresetKind::BrushedSteel => Self::build_brushed_steel(),
            PresetKind::RedBrickWall => Self::build_red_brick_wall(),
            PresetKind::OakWoodPlanks => Self::build_oak_wood_planks(),
            PresetKind::CarraraMarble => Self::build_carrara_marble(),
            PresetKind::CarbonFiberWeave => Self::build_carbon_fiber(),
            PresetKind::SciFiVoronoiArmor => Self::build_scifi_voronoi_armor(),
        }
    }

    pub fn output_node_id(&self) -> Option<u32> {
        self.nodes
            .iter()
            .find(|n| n.kind == NodeKind::PbrOutput)
            .map(|n| n.id)
    }

    pub fn find_node(&self, id: u32) -> Option<&GraphNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn find_node_mut(&mut self, id: u32) -> Option<&mut GraphNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn selected(&self) -> Option<&GraphNode> {
        self.find_node(self.selected_node)
            .or_else(|| self.nodes.first())
    }

    pub fn selected_mut(&mut self) -> Option<&mut GraphNode> {
        let id = self.selected_node;
        if self.nodes.iter().any(|n| n.id == id) {
            self.find_node_mut(id)
        } else {
            self.nodes.first_mut()
        }
    }

    pub fn add_node(&mut self, kind: NodeKind) -> Option<u32> {
        if self.nodes.len() >= MAX_NODES_GRAPH {
            return None;
        }
        if kind == NodeKind::PbrOutput && self.output_node_id().is_some() {
            return None;
        }
        let id = self.next_node_id;
        self.next_node_id += 1;
        let idx = self.nodes.len() as i32;
        let col = match kind.category() {
            NodeCategory::Generator => 0,
            NodeCategory::Filter => 1 + (idx % 2),
            NodeCategory::Output => 3,
        };
        let row = (idx % 4) as i32;
        let x = (12 + col * 118).clamp(8, GRAPH_W - NODE_W - 8);
        let y = (16 + row * 62).clamp(8, GRAPH_H - HINT_RESERVE_H - kind.height());
        let node = GraphNode {
            id,
            kind,
            name: format!("{} {}", kind.short_label(), id),
            x,
            y,
            params: NodeParams::default_for(kind),
        };
        self.nodes.push(node);
        self.selected_node = id;
        Some(id)
    }

    pub fn delete_selected_node(&mut self) -> bool {
        let Some(pos) = self.nodes.iter().position(|n| n.id == self.selected_node) else {
            return false;
        };
        if self.nodes[pos].kind == NodeKind::PbrOutput {
            return false; // Never delete the PBR Output sink
        }
        let removed_id = self.nodes[pos].id;
        self.nodes.remove(pos);
        self.edges
            .retain(|e| e.from_node != removed_id && e.to_node != removed_id);
        self.selected_node = self
            .nodes
            .get(pos.saturating_sub(1))
            .or_else(|| self.nodes.first())
            .map(|n| n.id)
            .unwrap_or(0);
        true
    }

    /// Check whether adding `from -> to` would introduce a directed cycle.
    pub fn would_create_cycle(&self, from_node: u32, to_node: u32) -> bool {
        if from_node == to_node {
            return true;
        }
        // BFS/DFS starting at `to_node`: if we can reach `from_node`, adding `from->to` closes a cycle.
        let mut stack = vec![to_node];
        let mut visited: Vec<u32> = Vec::new();
        while let Some(cur) = stack.pop() {
            if cur == from_node {
                return true;
            }
            if visited.contains(&cur) {
                continue;
            }
            visited.push(cur);
            for e in &self.edges {
                if e.from_node == cur {
                    stack.push(e.to_node);
                }
            }
        }
        false
    }

    /// Connect `from_node` output to `(to_node, to_pin)`, replacing any existing input on that pin.
    pub fn connect(&mut self, from_node: u32, to_node: u32, to_pin: u8) -> bool {
        let Some(src) = self.find_node(from_node) else {
            return false;
        };
        if src.kind.output_pin().is_none() {
            return false;
        }
        let Some(dst) = self.find_node(to_node) else {
            return false;
        };
        if (to_pin as usize) >= dst.kind.input_pins().len() {
            return false;
        }
        if self.would_create_cycle(from_node, to_node) {
            return false;
        }
        self.edges
            .retain(|e| !(e.to_node == to_node && e.to_pin == to_pin));
        self.edges.push(GraphEdge {
            from_node,
            from_pin: 0,
            to_node,
            to_pin,
        });
        true
    }

    pub fn disconnect_input(&mut self, to_node: u32, to_pin: u8) -> bool {
        let before = self.edges.len();
        self.edges
            .retain(|e| !(e.to_node == to_node && e.to_pin == to_pin));
        self.edges.len() != before
    }

    pub fn clear_selected_wires(&mut self) -> bool {
        let id = self.selected_node;
        let before = self.edges.len();
        self.edges.retain(|e| e.from_node != id && e.to_node != id);
        self.edges.len() != before
    }

    /// Smart one-click wire: connects the selected node's output to the most sensible PBR Output pin
    /// (ColorRamp -> Albedo, HeightToNormal -> Normal, others -> Height).
    pub fn quick_wire_selected_to_output(&mut self) -> bool {
        let Some(out_id) = self.output_node_id() else {
            return false;
        };
        let Some(sel) = self.selected().cloned() else {
            return false;
        };
        if sel.id == out_id {
            return false;
        }
        let pin = match sel.kind {
            NodeKind::ColorRamp => 0,      // Albedo
            NodeKind::HeightToNormal => 3, // Normal
            _ => 4,                        // Height
        };
        self.connect(sel.id, out_id, pin)
    }

    pub fn select_next_node(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let idx = self
            .nodes
            .iter()
            .position(|n| n.id == self.selected_node)
            .map(|i| (i + 1) % self.nodes.len())
            .unwrap_or(0);
        self.selected_node = self.nodes[idx].id;
    }

    pub fn select_prev_node(&mut self) {
        if self.nodes.is_empty() {
            return;
        }
        let len = self.nodes.len();
        let idx = self
            .nodes
            .iter()
            .position(|n| n.id == self.selected_node)
            .map(|i| (i + len - 1) % len)
            .unwrap_or(0);
        self.selected_node = self.nodes[idx].id;
    }

    pub fn move_node(&mut self, id: u32, x: i32, y: i32) {
        if let Some(n) = self.find_node_mut(id) {
            let h = n.kind.height();
            n.x = x.clamp(6, GRAPH_W - NODE_W - 6);
            n.y = y.clamp(8, GRAPH_H - HINT_RESERVE_H - h);
        }
    }

    /// Clean layered topological auto-layout into 4 neat columns inside `GRAPH_W x GRAPH_H`,
    /// keeping the bottom `HINT_RESERVE_H` margin clear for the canvas hint badge.
    pub fn auto_layout(&mut self) {
        let order = self.topo_order();
        let mut depths: Vec<(u32, usize)> = self.nodes.iter().map(|n| (n.id, 0usize)).collect();
        for &uid in &order {
            let du = depths.iter().find(|x| x.0 == uid).map(|x| x.1).unwrap_or(0);
            for e in &self.edges {
                if e.from_node == uid {
                    if let Some(slot) = depths.iter_mut().find(|x| x.0 == e.to_node) {
                        if du + 1 > slot.1 {
                            slot.1 = du + 1;
                        }
                    }
                }
            }
        }

        let mut cols: [Vec<u32>; 4] = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for n in &self.nodes {
            let col = match n.kind {
                NodeKind::PbrOutput => 3,
                k if k.category() == NodeCategory::Generator => 0,
                _ => {
                    // Nodes feeding other non-output filter nodes belong strictly in col 1
                    // (even if they also connect directly to PbrOutput Height pin!).
                    let feeds_non_output = self.edges.iter().any(|e| {
                        e.from_node == n.id
                            && self
                                .find_node(e.to_node)
                                .map(|d| d.kind != NodeKind::PbrOutput)
                                .unwrap_or(false)
                    });
                    if feeds_non_output {
                        1
                    } else {
                        let depth = depths.iter().find(|x| x.0 == n.id).map(|x| x.1).unwrap_or(0);
                        let feeds_out = self.edges.iter().any(|e| {
                            e.from_node == n.id
                                && self
                                    .find_node(e.to_node)
                                    .map(|d| d.kind == NodeKind::PbrOutput)
                                    .unwrap_or(false)
                        });
                        if matches!(n.kind, NodeKind::ColorRamp | NodeKind::HeightToNormal)
                            || feeds_out
                            || depth >= 2
                        {
                            2
                        } else {
                            1
                        }
                    }
                }
            };
            cols[col].push(n.id);
        }

        let xs = [10, 130, 248, 366];
        let top_margin = 14;
        let usable_h = GRAPH_H - top_margin - HINT_RESERVE_H;
        for (c, ids) in cols.iter().enumerate() {
            let count = ids.len().max(1) as i32;
            for (r, &id) in ids.iter().enumerate() {
                if let Some(n) = self.find_node_mut(id) {
                    let h = n.kind.height();
                    let slot_h = usable_h / count;
                    let y = top_margin + (r as i32) * slot_h + ((slot_h - h) / 2).max(0);
                    n.x = xs[c];
                    n.y = y.clamp(top_margin, GRAPH_H - HINT_RESERVE_H - h);
                }
            }
        }
    }

    /// Kahn's topological sort of all node IDs.
    pub fn topo_order(&self) -> Vec<u32> {
        let mut indeg: Vec<(u32, usize)> = self.nodes.iter().map(|n| (n.id, 0usize)).collect();
        for e in &self.edges {
            if let Some(slot) = indeg.iter_mut().find(|x| x.0 == e.to_node) {
                slot.1 += 1;
            }
        }
        let mut queue: Vec<u32> = indeg
            .iter()
            .filter(|(_, d)| *d == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        let mut head = 0usize;
        while head < queue.len() {
            let u = queue[head];
            head += 1;
            order.push(u);
            for e in &self.edges {
                if e.from_node == u {
                    if let Some(slot) = indeg.iter_mut().find(|x| x.0 == e.to_node) {
                        slot.1 = slot.1.saturating_sub(1);
                        if slot.1 == 0 {
                            queue.push(e.to_node);
                        }
                    }
                }
            }
        }
        // Fallback append any disconnected/remaining nodes cleanly
        for n in &self.nodes {
            if !order.contains(&n.id) {
                order.push(n.id);
            }
        }
        order
    }

    // ------------------------------------------------------------------------
    // Curated 6 One-Click Material Graph Presets
    // ------------------------------------------------------------------------

    fn make_node(id: u32, kind: NodeKind, name: &str, x: i32, y: i32, params: NodeParams) -> GraphNode {
        GraphNode {
            id,
            kind,
            name: String::from(name),
            x,
            y,
            params,
        }
    }

    fn build_red_brick_wall() -> Self {
        let mut p_brick = NodeParams::default_for(NodeKind::BrickWall);
        p_brick.scale = 4;
        p_brick.seed = 17;
        p_brick.roughness = 11; // mortar gap
        p_brick.contrast = 78;  // crisp edge bevel

        let mut p_noise = NodeParams::default_for(NodeKind::PerlinFbm);
        p_noise.scale = 8;
        p_noise.octaves = 4;
        p_noise.seed = 91;
        p_noise.roughness = 58;
        p_noise.contrast = 65;

        let mut p_blend = NodeParams::default_for(NodeKind::Blend);
        p_blend.mode = 1; // Multiply weathering onto brick height
        p_blend.contrast = 38;

        let mut p_ramp = NodeParams::default_for(NodeKind::ColorRamp);
        p_ramp.apply_palette(0); // Terracotta Brick
        p_ramp.contrast = 62;

        let mut p_rough = NodeParams::default_for(NodeKind::Invert);
        p_rough.contrast = 65;
        p_rough.roughness = 78;

        let mut p_norm = NodeParams::default_for(NodeKind::HeightToNormal);
        p_norm.normal_strength = 85;

        let mut p_out = NodeParams::default_for(NodeKind::PbrOutput);
        p_out.roughness = 80;
        p_out.metallic = 0;
        p_out.normal_strength = 60;

        Self {
            name: String::from("brick"),
            preset_label: String::from(PresetKind::RedBrickWall.label()),
            map_size: 128,
            next_node_id: 8,
            selected_node: 1,
            nodes: vec![
                Self::make_node(1, NodeKind::BrickWall, "Brick Wall", 10, 32, p_brick),
                Self::make_node(2, NodeKind::PerlinFbm, "Clay Wear", 10, 168, p_noise),
                Self::make_node(3, NodeKind::Blend, "Weathered Hgt", 130, 96, p_blend),
                Self::make_node(4, NodeKind::ColorRamp, "Brick Albedo", 248, 18, p_ramp),
                Self::make_node(5, NodeKind::Invert, "Mortar Rough", 248, 106, p_rough),
                Self::make_node(6, NodeKind::HeightToNormal, "Brick Normal", 248, 194, p_norm),
                Self::make_node(7, NodeKind::PbrOutput, "PBR Output", 366, 78, p_out),
            ],
            edges: vec![
                GraphEdge { from_node: 1, from_pin: 0, to_node: 3, to_pin: 0 },
                GraphEdge { from_node: 2, from_pin: 0, to_node: 3, to_pin: 1 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 4, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 5, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 6, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 7, to_pin: 0 }, // Albedo
                GraphEdge { from_node: 5, from_pin: 0, to_node: 7, to_pin: 1 }, // Roughness
                GraphEdge { from_node: 6, from_pin: 0, to_node: 7, to_pin: 3 }, // Normal
                GraphEdge { from_node: 3, from_pin: 0, to_node: 7, to_pin: 4 }, // Height
            ],
        }
    }

    fn build_brushed_steel() -> Self {
        let mut p_streaks = NodeParams::default_for(NodeKind::WoodGrain);
        p_streaks.scale = 14;
        p_streaks.octaves = 4;
        p_streaks.seed = 303;
        p_streaks.contrast = 45;
        p_streaks.metallic = 95; // anisotropic brush mode

        let mut p_micro = NodeParams::default_for(NodeKind::PerlinFbm);
        p_micro.scale = 12;
        p_micro.octaves = 3;
        p_micro.seed = 77;
        p_micro.roughness = 50;
        p_micro.contrast = 52;

        let mut p_blend = NodeParams::default_for(NodeKind::Blend);
        p_blend.mode = 0; // Mix
        p_blend.contrast = 35;

        let mut p_ramp = NodeParams::default_for(NodeKind::ColorRamp);
        p_ramp.apply_palette(1); // Brushed Steel
        p_ramp.contrast = 50;

        let mut p_rgh = NodeParams::default_for(NodeKind::Levels);
        p_rgh.contrast = 35;
        p_rgh.roughness = 26; // crisp low roughness for brushed steel

        let mut p_norm = NodeParams::default_for(NodeKind::HeightToNormal);
        p_norm.normal_strength = 28;

        let mut p_out = NodeParams::default_for(NodeKind::PbrOutput);
        p_out.roughness = 28;
        p_out.metallic = 94;
        p_out.normal_strength = 45;

        Self {
            name: String::from("brushed_steel"),
            preset_label: String::from(PresetKind::BrushedSteel.label()),
            map_size: 128,
            next_node_id: 8,
            selected_node: 1,
            nodes: vec![
                Self::make_node(1, NodeKind::WoodGrain, "Brush Streaks", 10, 32, p_streaks),
                Self::make_node(2, NodeKind::PerlinFbm, "Micro Grain", 10, 168, p_micro),
                Self::make_node(3, NodeKind::Blend, "Steel Blend", 130, 96, p_blend),
                Self::make_node(4, NodeKind::ColorRamp, "Steel Albedo", 248, 18, p_ramp),
                Self::make_node(5, NodeKind::Levels, "Sheen Rough", 248, 106, p_rgh),
                Self::make_node(6, NodeKind::HeightToNormal, "Brush Normal", 248, 194, p_norm),
                Self::make_node(7, NodeKind::PbrOutput, "PBR Output", 366, 78, p_out),
            ],
            edges: vec![
                GraphEdge { from_node: 1, from_pin: 0, to_node: 3, to_pin: 0 },
                GraphEdge { from_node: 2, from_pin: 0, to_node: 3, to_pin: 1 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 4, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 5, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 6, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 7, to_pin: 0 },
                GraphEdge { from_node: 5, from_pin: 0, to_node: 7, to_pin: 1 },
                GraphEdge { from_node: 6, from_pin: 0, to_node: 7, to_pin: 3 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 7, to_pin: 4 },
            ],
        }
    }

    fn build_oak_wood_planks() -> Self {
        let mut p_wood = NodeParams::default_for(NodeKind::WoodGrain);
        p_wood.scale = 5;
        p_wood.octaves = 4;
        p_wood.seed = 204;
        p_wood.contrast = 70;
        p_wood.roughness = 55;

        let mut p_planks = NodeParams::default_for(NodeKind::BrickWall);
        p_planks.scale = 2; // wide planks
        p_planks.seed = 55;
        p_planks.roughness = 5; // thin plank seams
        p_planks.contrast = 90;

        let mut p_blend = NodeParams::default_for(NodeKind::Blend);
        p_blend.mode = 1; // Multiply grain with plank seams
        p_blend.contrast = 85;

        let mut p_ramp = NodeParams::default_for(NodeKind::ColorRamp);
        p_ramp.apply_palette(2); // Oak Wood
        p_ramp.contrast = 58;

        let mut p_rgh = NodeParams::default_for(NodeKind::Levels);
        p_rgh.contrast = 45;
        p_rgh.roughness = 52; // satin oak finish

        let mut p_norm = NodeParams::default_for(NodeKind::HeightToNormal);
        p_norm.normal_strength = 55;

        let mut p_out = NodeParams::default_for(NodeKind::PbrOutput);
        p_out.roughness = 54;
        p_out.metallic = 0;
        p_out.normal_strength = 55;

        Self {
            name: String::from("oak_planks"),
            preset_label: String::from(PresetKind::OakWoodPlanks.label()),
            map_size: 128,
            next_node_id: 8,
            selected_node: 1,
            nodes: vec![
                Self::make_node(1, NodeKind::WoodGrain, "Oak Grain", 10, 32, p_wood),
                Self::make_node(2, NodeKind::BrickWall, "Plank Seams", 10, 168, p_planks),
                Self::make_node(3, NodeKind::Blend, "Plank Height", 130, 96, p_blend),
                Self::make_node(4, NodeKind::ColorRamp, "Oak Albedo", 248, 18, p_ramp),
                Self::make_node(5, NodeKind::Levels, "Satin Rough", 248, 106, p_rgh),
                Self::make_node(6, NodeKind::HeightToNormal, "Grain Normal", 248, 194, p_norm),
                Self::make_node(7, NodeKind::PbrOutput, "PBR Output", 366, 78, p_out),
            ],
            edges: vec![
                GraphEdge { from_node: 1, from_pin: 0, to_node: 3, to_pin: 0 },
                GraphEdge { from_node: 2, from_pin: 0, to_node: 3, to_pin: 1 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 4, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 5, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 6, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 7, to_pin: 0 },
                GraphEdge { from_node: 5, from_pin: 0, to_node: 7, to_pin: 1 },
                GraphEdge { from_node: 6, from_pin: 0, to_node: 7, to_pin: 3 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 7, to_pin: 4 },
            ],
        }
    }

    fn build_carrara_marble() -> Self {
        let mut p_marble = NodeParams::default_for(NodeKind::MarbleVeins);
        p_marble.scale = 3;
        p_marble.octaves = 5;
        p_marble.seed = 608;
        p_marble.contrast = 82;
        p_marble.roughness = 58;

        let mut p_cloud = NodeParams::default_for(NodeKind::PerlinFbm);
        p_cloud.scale = 3;
        p_cloud.octaves = 4;
        p_cloud.seed = 123;
        p_cloud.contrast = 50;

        let mut p_blend = NodeParams::default_for(NodeKind::Blend);
        p_blend.mode = 3; // Screen softens background cloud
        p_blend.contrast = 28;

        let mut p_ramp = NodeParams::default_for(NodeKind::ColorRamp);
        p_ramp.apply_palette(3); // Carrara Marble
        p_ramp.contrast = 68;

        let mut p_blur = NodeParams::default_for(NodeKind::BoxBlur);
        p_blur.scale = 2;

        let mut p_rgh = NodeParams::default_for(NodeKind::Levels);
        p_rgh.contrast = 35;
        p_rgh.roughness = 16; // polished glossy marble!

        let mut p_norm = NodeParams::default_for(NodeKind::HeightToNormal);
        p_norm.normal_strength = 22;

        let mut p_out = NodeParams::default_for(NodeKind::PbrOutput);
        p_out.roughness = 18;
        p_out.metallic = 0;
        p_out.normal_strength = 45;

        Self {
            name: String::from("carrara_marble"),
            preset_label: String::from(PresetKind::CarraraMarble.label()),
            map_size: 128,
            next_node_id: 9,
            selected_node: 1,
            nodes: vec![
                Self::make_node(1, NodeKind::MarbleVeins, "Marble Veins", 10, 28, p_marble),
                Self::make_node(2, NodeKind::PerlinFbm, "Stone Cloud", 10, 168, p_cloud),
                Self::make_node(3, NodeKind::Blend, "Marble Mix", 130, 48, p_blend),
                Self::make_node(4, NodeKind::BoxBlur, "Polish Blur", 130, 176, p_blur),
                Self::make_node(5, NodeKind::ColorRamp, "Marble Albedo", 248, 18, p_ramp),
                Self::make_node(6, NodeKind::Levels, "Gloss Rough", 248, 106, p_rgh),
                Self::make_node(7, NodeKind::HeightToNormal, "Vein Normal", 248, 194, p_norm),
                Self::make_node(8, NodeKind::PbrOutput, "PBR Output", 366, 78, p_out),
            ],
            edges: vec![
                GraphEdge { from_node: 1, from_pin: 0, to_node: 3, to_pin: 0 },
                GraphEdge { from_node: 2, from_pin: 0, to_node: 3, to_pin: 1 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 4, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 5, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 6, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 7, to_pin: 0 },
                GraphEdge { from_node: 5, from_pin: 0, to_node: 8, to_pin: 0 },
                GraphEdge { from_node: 6, from_pin: 0, to_node: 8, to_pin: 1 },
                GraphEdge { from_node: 7, from_pin: 0, to_node: 8, to_pin: 3 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 8, to_pin: 4 },
            ],
        }
    }

    fn build_carbon_fiber() -> Self {
        let mut p_weave = NodeParams::default_for(NodeKind::CheckerTiles);
        p_weave.scale = 8;
        p_weave.mode = 1; // 2x2 Twill Carbon Fiber Weave!
        p_weave.contrast = 75;

        let mut p_grad = NodeParams::default_for(NodeKind::Gradient);
        p_grad.scale = 4;
        p_grad.mode = 3; // Diamond subtle fiber shimmer
        p_grad.contrast = 45;

        let mut p_blend = NodeParams::default_for(NodeKind::Blend);
        p_blend.mode = 0; // Mix
        p_blend.contrast = 18;

        let mut p_ramp = NodeParams::default_for(NodeKind::ColorRamp);
        p_ramp.apply_palette(4); // Carbon Fiber
        p_ramp.contrast = 64;

        let mut p_rgh = NodeParams::default_for(NodeKind::Levels);
        p_rgh.contrast = 45;
        p_rgh.roughness = 28; // clearcoat carbon sheen

        let mut p_norm = NodeParams::default_for(NodeKind::HeightToNormal);
        p_norm.normal_strength = 68;

        let mut p_out = NodeParams::default_for(NodeKind::PbrOutput);
        p_out.roughness = 30;
        p_out.metallic = 38;
        p_out.normal_strength = 60;

        Self {
            name: String::from("carbon_fiber"),
            preset_label: String::from(PresetKind::CarbonFiberWeave.label()),
            map_size: 128,
            next_node_id: 8,
            selected_node: 1,
            nodes: vec![
                Self::make_node(1, NodeKind::CheckerTiles, "Twill Weave", 10, 32, p_weave),
                Self::make_node(2, NodeKind::Gradient, "Fiber Sheen", 10, 168, p_grad),
                Self::make_node(3, NodeKind::Blend, "Weave Height", 130, 96, p_blend),
                Self::make_node(4, NodeKind::ColorRamp, "Carbon Albedo", 248, 18, p_ramp),
                Self::make_node(5, NodeKind::Levels, "Clearcoat Rgh", 248, 106, p_rgh),
                Self::make_node(6, NodeKind::HeightToNormal, "Weave Normal", 248, 194, p_norm),
                Self::make_node(7, NodeKind::PbrOutput, "PBR Output", 366, 78, p_out),
            ],
            edges: vec![
                GraphEdge { from_node: 1, from_pin: 0, to_node: 3, to_pin: 0 },
                GraphEdge { from_node: 2, from_pin: 0, to_node: 3, to_pin: 1 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 4, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 5, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 6, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 7, to_pin: 0 },
                GraphEdge { from_node: 5, from_pin: 0, to_node: 7, to_pin: 1 },
                GraphEdge { from_node: 6, from_pin: 0, to_node: 7, to_pin: 3 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 7, to_pin: 4 },
            ],
        }
    }

    fn build_scifi_voronoi_armor() -> Self {
        let mut p_vor = NodeParams::default_for(NodeKind::Voronoi);
        p_vor.scale = 5;
        p_vor.seed = 707;
        p_vor.mode = 1; // F2-F1 panel seams
        p_vor.contrast = 92;

        let mut p_noise = NodeParams::default_for(NodeKind::PerlinFbm);
        p_noise.scale = 8;
        p_noise.octaves = 4;
        p_noise.seed = 404;
        p_noise.mode = 1; // Ridged micro-detail
        p_noise.contrast = 55;

        let mut p_blend = NodeParams::default_for(NodeKind::Blend);
        p_blend.mode = 1; // Multiply micro-wear into armor plates
        p_blend.contrast = 26;

        let mut p_ramp = NodeParams::default_for(NodeKind::ColorRamp);
        p_ramp.apply_palette(5); // Sci-Fi Armor (cyan seams + titanium plates)
        p_ramp.contrast = 74;

        let mut p_rgh = NodeParams::default_for(NodeKind::Invert);
        p_rgh.roughness = 35;

        let mut p_norm = NodeParams::default_for(NodeKind::HeightToNormal);
        p_norm.normal_strength = 95;

        let mut p_out = NodeParams::default_for(NodeKind::PbrOutput);
        p_out.roughness = 30;
        p_out.metallic = 88;
        p_out.normal_strength = 65;

        Self {
            name: String::from("scifi_armor"),
            preset_label: String::from(PresetKind::SciFiVoronoiArmor.label()),
            map_size: 128,
            next_node_id: 8,
            selected_node: 1,
            nodes: vec![
                Self::make_node(1, NodeKind::Voronoi, "Armor Plates", 10, 32, p_vor),
                Self::make_node(2, NodeKind::PerlinFbm, "Hull Micro", 10, 168, p_noise),
                Self::make_node(3, NodeKind::Blend, "Armor Height", 130, 96, p_blend),
                Self::make_node(4, NodeKind::ColorRamp, "Titanium Alb", 248, 18, p_ramp),
                Self::make_node(5, NodeKind::Invert, "Seam Rough", 248, 106, p_rgh),
                Self::make_node(6, NodeKind::HeightToNormal, "Bevel Normal", 248, 194, p_norm),
                Self::make_node(7, NodeKind::PbrOutput, "PBR Output", 366, 78, p_out),
            ],
            edges: vec![
                GraphEdge { from_node: 1, from_pin: 0, to_node: 3, to_pin: 0 },
                GraphEdge { from_node: 2, from_pin: 0, to_node: 3, to_pin: 1 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 4, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 5, to_pin: 0 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 6, to_pin: 0 },
                GraphEdge { from_node: 4, from_pin: 0, to_node: 7, to_pin: 0 },
                GraphEdge { from_node: 5, from_pin: 0, to_node: 7, to_pin: 1 },
                GraphEdge { from_node: 6, from_pin: 0, to_node: 7, to_pin: 3 },
                GraphEdge { from_node: 3, from_pin: 0, to_node: 7, to_pin: 4 },
            ],
        }
    }
}

/// 16-level Undo/Redo history stack for `MaterialGraph`.
#[derive(Debug, Clone, Default)]
pub struct GraphHistory {
    undo_stack: Vec<MaterialGraph>,
    redo_stack: Vec<MaterialGraph>,
}

impl GraphHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, snapshot: MaterialGraph) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, current: &mut MaterialGraph) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(current.clone());
        *current = prev;
        true
    }

    pub fn redo(&mut self, current: &mut MaterialGraph) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(current.clone());
        *current = next;
        true
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }
}
