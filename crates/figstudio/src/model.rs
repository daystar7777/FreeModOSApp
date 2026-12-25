//! FigStudio Pro — Core UI/UX design model, Auto-Layout engine, Design Tokens,
//! live CSS generator, and preloaded 3-screen interactive FreeModOS prototype.
//! 100% original MIT-licensed `no_std + alloc` code.

use alloc::{format, string::String, vec::Vec};
use gui_core::Color;
use studio_io::RgbaImage;

// ============================================================================
// Colors & Design Tokens
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    pub const TRANSPARENT: Self = Self::rgba(0, 0, 0, 0);
    pub const WHITE: Self = Self::rgb(255, 255, 255);
    pub const INK: Self = Self::rgb(15, 23, 42);

    #[inline]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    #[inline]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    #[inline]
    pub const fn from_hex(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xFF) as u8,
            g: ((hex >> 8) & 0xFF) as u8,
            b: (hex & 0xFF) as u8,
            a: 255,
        }
    }

    #[inline]
    pub const fn to_gui_color(self) -> Color {
        Color::rgba(self.r, self.g, self.b, self.a)
    }

    #[inline]
    pub const fn to_rgba_u32(self) -> u32 {
        RgbaImage::pack(self.r, self.g, self.b, self.a)
    }

    pub fn to_hex_string(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn to_css(self) -> String {
        if self.a == 0 {
            String::from("transparent")
        } else if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            let alpha_pct = ((self.a as u32) * 100 + 127) / 255;
            format!(
                "rgba({}, {}, {}, {}.{:02})",
                self.r,
                self.g,
                self.b,
                alpha_pct / 100,
                alpha_pct % 100
            )
        }
    }

    pub fn parse_hex(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.eq_ignore_ascii_case("transparent") || t.eq_ignore_ascii_case("none") {
            return Some(Self::TRANSPARENT);
        }
        let hex = t.strip_prefix('#')?;
        match hex.len() {
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                Some(Self::rgb(r, g, b))
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
                let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
                Some(Self::rgba(r, g, b, a))
            }
            _ => None,
        }
    }

    /// Pick a legible foreground ink (white or dark slate) against this fill color.
    pub fn contrasting_ink(self) -> Self {
        let lum = (self.r as u32 * 299 + self.g as u32 * 587 + self.b as u32 * 114) / 1000;
        if lum < 145 {
            Self::WHITE
        } else {
            Self::INK
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DesignToken {
    pub name: &'static str,
    pub css_var: &'static str,
    pub color: ColorRgba,
}

pub const TOKEN_COUNT: usize = 8;

pub const DESIGN_TOKENS: [DesignToken; TOKEN_COUNT] = [
    DesignToken { name: "Primary", css_var: "--token-primary", color: ColorRgba::from_hex(0x2563EB) },
    DesignToken { name: "Accent", css_var: "--token-accent", color: ColorRgba::from_hex(0x06B6D4) },
    DesignToken { name: "Success", css_var: "--token-success", color: ColorRgba::from_hex(0x10B981) },
    DesignToken { name: "Warning", css_var: "--token-warning", color: ColorRgba::from_hex(0xF59E0B) },
    DesignToken { name: "Danger", css_var: "--token-danger", color: ColorRgba::from_hex(0xEF4444) },
    DesignToken { name: "Surface", css_var: "--token-surface", color: ColorRgba::from_hex(0xFFFFFF) },
    DesignToken { name: "MutedBg", css_var: "--token-muted-bg", color: ColorRgba::from_hex(0xE2E8F0) },
    DesignToken { name: "Ink", css_var: "--token-ink", color: ColorRgba::from_hex(0x0F172A) },
];

pub fn token_color(idx: usize) -> ColorRgba {
    DESIGN_TOKENS
        .get(idx)
        .map(|t| t.color)
        .unwrap_or(DESIGN_TOKENS[0].color)
}

pub fn token_name(idx: usize) -> &'static str {
    DESIGN_TOKENS
        .get(idx)
        .map(|t| t.name)
        .unwrap_or("Primary")
}

// ============================================================================
// Frame Presets, Node Kinds, Auto-Layout, Components
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FramePreset {
    Desktop1440,
    Mobile390,
    Tablet768,
    Card320,
}

impl FramePreset {
    pub const ALL: [Self; 4] = [
        Self::Desktop1440,
        Self::Mobile390,
        Self::Tablet768,
        Self::Card320,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Desktop1440 => "Desktop 1440",
            Self::Mobile390 => "Mobile 390",
            Self::Tablet768 => "Tablet 768",
            Self::Card320 => "Card Component",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Desktop1440 => "Desk",
            Self::Mobile390 => "Mob",
            Self::Tablet768 => "Tab",
            Self::Card320 => "Card",
        }
    }

    pub const fn size(self) -> (i32, i32) {
        match self {
            Self::Desktop1440 => (1440, 900),
            Self::Mobile390 => (390, 720),
            Self::Tablet768 => (768, 1024),
            Self::Card320 => (320, 220),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Frame,
    Button,
    Text,
    Input,
    Card,
    Avatar,
    Badge,
}

impl NodeKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Frame => "Frame",
            Self::Button => "Button",
            Self::Text => "Text",
            Self::Input => "Input",
            Self::Card => "Card",
            Self::Avatar => "Avatar",
            Self::Badge => "Badge",
        }
    }

    pub fn from_str_tag(s: &str) -> Self {
        match s {
            "Frame" => Self::Frame,
            "Button" => Self::Button,
            "Text" => Self::Text,
            "Input" => Self::Input,
            "Card" => Self::Card,
            "Avatar" => Self::Avatar,
            "Badge" => Self::Badge,
            _ => Self::Card,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoLayoutMode {
    None,
    Vertical,
    Horizontal,
}

impl AutoLayoutMode {
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Vertical => "Vertical",
            Self::Horizontal => "Horizontal",
        }
    }

    pub const fn css_flex_direction(self) -> Option<&'static str> {
        match self {
            Self::None => None,
            Self::Vertical => Some("column"),
            Self::Horizontal => Some("row"),
        }
    }

    pub fn from_str_tag(s: &str) -> Self {
        match s {
            "Vertical" | "vertical" | "column" => Self::Vertical,
            "Horizontal" | "horizontal" | "row" => Self::Horizontal,
            _ => Self::None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossAlign {
    Start,
    Center,
    Stretch,
}

impl CrossAlign {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Start => "Start",
            Self::Center => "Center",
            Self::Stretch => "Stretch",
        }
    }

    pub const fn css_value(self) -> &'static str {
        match self {
            Self::Start => "flex-start",
            Self::Center => "center",
            Self::Stretch => "stretch",
        }
    }

    pub fn from_str_tag(s: &str) -> Self {
        match s {
            "Center" | "center" => Self::Center,
            "Stretch" | "stretch" => Self::Stretch,
            _ => Self::Start,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentKind {
    PrimaryButton,
    NavBar,
    MetricCard,
    InputGroup,
}

impl ComponentKind {
    pub const ALL: [Self; 4] = [
        Self::PrimaryButton,
        Self::NavBar,
        Self::MetricCard,
        Self::InputGroup,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::PrimaryButton => "Primary Button",
            Self::NavBar => "Nav Bar",
            Self::MetricCard => "Metric Card",
            Self::InputGroup => "Input Group",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::PrimaryButton => "+ Primary Btn",
            Self::NavBar => "+ Nav Bar",
            Self::MetricCard => "+ Metric Card",
            Self::InputGroup => "+ Input Group",
        }
    }
}

// ============================================================================
// UI Node & World Bounding Box
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiNode {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub name: String,
    pub kind: NodeKind,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub fill: ColorRgba,
    pub stroke: Option<ColorRgba>,
    pub stroke_width: u8,
    pub text_color: ColorRgba,
    pub text: String,
    pub font_size: u16,
    pub bold: bool,
    pub radius: u16,
    pub shadow: bool,
    pub opacity: u8,
    pub visible: bool,
    pub auto_layout: AutoLayoutMode,
    pub gap: i32,
    pub pad_x: i32,
    pub pad_y: i32,
    pub align_items: CrossAlign,
    pub link_target: Option<u32>,
    pub link_back: bool,
    pub component_tag: Option<String>,
}

impl UiNode {
    pub fn new_frame(id: u32, parent_id: Option<u32>, name: &str, x: i32, y: i32, w: i32, h: i32) -> Self {
        Self {
            id,
            parent_id,
            name: String::from(name),
            kind: NodeKind::Frame,
            x,
            y,
            w,
            h,
            fill: ColorRgba::from_hex(0xF8FAFC),
            stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
            stroke_width: 1,
            text_color: ColorRgba::INK,
            text: String::new(),
            font_size: 14,
            bold: false,
            radius: 18,
            shadow: parent_id.is_none(),
            opacity: 100,
            visible: true,
            auto_layout: AutoLayoutMode::Vertical,
            gap: 14,
            pad_x: 18,
            pad_y: 18,
            align_items: CrossAlign::Stretch,
            link_target: None,
            link_back: false,
            component_tag: None,
        }
    }

    pub fn is_top_frame(&self) -> bool {
        self.parent_id.is_none() && self.kind == NodeKind::Frame
    }

    pub fn is_hotspot(&self) -> bool {
        self.link_target.is_some() || self.link_back
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl WorldRect {
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn cx(self) -> i32 {
        self.x + self.w / 2
    }

    pub fn cy(self) -> i32 {
        self.y + self.h / 2
    }
}

/// Compute absolute canvas-space rect for any node iteratively (depth-bounded, zero recursion).
pub fn node_world_rect(nodes: &[UiNode], node_id: u32) -> Option<WorldRect> {
    let target = nodes.iter().find(|n| n.id == node_id)?;
    let mut x = target.x;
    let mut y = target.y;
    let w = target.w;
    let h = target.h;
    let mut cur_parent = target.parent_id;
    let mut hops = 0usize;
    while let Some(pid) = cur_parent {
        if hops >= 16 {
            break;
        }
        hops += 1;
        if let Some(p) = nodes.iter().find(|n| n.id == pid) {
            x += p.x;
            y += p.y;
            cur_parent = p.parent_id;
        } else {
            break;
        }
    }
    Some(WorldRect { x, y, w, h })
}

/// Find the root top-level Screen Frame ID that owns `node_id`.
pub fn root_frame_of(nodes: &[UiNode], node_id: u32) -> Option<u32> {
    let mut cur = node_id;
    for _ in 0..16 {
        let n = nodes.iter().find(|x| x.id == cur)?;
        match n.parent_id {
            None => return Some(n.id),
            Some(pid) => cur = pid,
        }
    }
    None
}

/// Recompute Auto-Layout coordinates for all `Frame` containers (top-down width stretch + flow).
/// Iterative, heap-safe, zero recursion.
pub fn recompute_auto_layout(nodes: &mut [UiNode]) {
    // Run 3 top-down passes so nested containers (depth up to 3) receive stretched widths first,
    // and then lay out their own children cleanly.
    for _pass in 0..3 {
        let frame_ids: Vec<u32> = nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Frame && n.auto_layout != AutoLayoutMode::None)
            .map(|n| n.id)
            .collect();

        for fid in frame_ids {
            let Some(frame) = nodes.iter().find(|n| n.id == fid).cloned() else {
                continue;
            };
            let child_indices: Vec<usize> = nodes
                .iter()
                .enumerate()
                .filter(|(_, n)| n.parent_id == Some(fid) && n.visible)
                .map(|(idx, _)| idx)
                .collect();
            if child_indices.is_empty() {
                continue;
            }

            let inner_w = (frame.w - frame.pad_x * 2).max(24);
            let inner_h = (frame.h - frame.pad_y * 2).max(20);
            let gap = frame.gap.max(0);

            match frame.auto_layout {
                AutoLayoutMode::Vertical => {
                    let mut cursor_y = frame.pad_y;
                    for &ci in &child_indices {
                        let c = &mut nodes[ci];
                        if frame.align_items == CrossAlign::Stretch && c.kind != NodeKind::Avatar && c.kind != NodeKind::Badge {
                            c.w = inner_w;
                            c.x = frame.pad_x;
                        } else if frame.align_items == CrossAlign::Center {
                            c.x = frame.pad_x + ((inner_w - c.w) / 2).max(0);
                        } else {
                            c.x = frame.pad_x;
                        }
                        c.y = cursor_y;
                        cursor_y += c.h + gap;
                    }
                }
                AutoLayoutMode::Horizontal => {
                    // For Stretch horizontal containers whose children are Cards/Frames/Buttons
                    // (like a 2-column KPI row), split width evenly if `align_items == Stretch`
                    let count = child_indices.len() as i32;
                    let total_gap = gap * (count - 1).max(0);
                    let even_w = ((inner_w - total_gap) / count.max(1)).max(32);

                    let mut cursor_x = frame.pad_x;
                    for &ci in &child_indices {
                        let c = &mut nodes[ci];
                        if frame.align_items == CrossAlign::Stretch {
                            if c.kind == NodeKind::Card || c.kind == NodeKind::Frame {
                                c.w = even_w;
                            }
                            c.y = frame.pad_y;
                            if c.kind == NodeKind::Card {
                                c.h = inner_h;
                            }
                        } else if frame.align_items == CrossAlign::Center {
                            c.y = frame.pad_y + ((inner_h - c.h) / 2).max(0);
                        } else {
                            c.y = frame.pad_y;
                        }
                        c.x = cursor_x;
                        cursor_x += c.w + gap;
                    }
                }
                AutoLayoutMode::None => {}
            }
        }
    }
}

// ============================================================================
// Live CSS & Design Tokens Generator
// ============================================================================

pub fn generate_tokens_css() -> String {
    let mut out = String::from(":root {\n");
    for t in DESIGN_TOKENS {
        out.push_str(&format!("  {}: {};\n", t.css_var, t.color.to_hex_string()));
    }
    out.push_str("  --radius-md: 12px;\n");
    out.push_str("  --shadow-elev: 0 8px 20px rgba(15, 23, 42, 0.14);\n");
    out.push('}');
    out
}

/// Generate clean, copy-ready CSS for a single selected `UiNode`.
pub fn generate_css_for_node(nodes: &[UiNode], node: &UiNode) -> String {
    let parent_is_flex = node
        .parent_id
        .and_then(|pid| nodes.iter().find(|p| p.id == pid))
        .map(|p| p.auto_layout != AutoLayoutMode::None)
        .unwrap_or(false);

    let mut css = format!("/* {} ({}) */\n", node.name, node.kind.name());

    if let Some(dir) = node.auto_layout.css_flex_direction() {
        if node.kind == NodeKind::Frame {
            css.push_str("display: flex;\n");
            css.push_str(&format!("flex-direction: {dir};\n"));
            css.push_str(&format!("gap: {}px;\n", node.gap));
            css.push_str(&format!("padding: {}px {}px;\n", node.pad_y, node.pad_x));
            css.push_str(&format!("align-items: {};\n", node.align_items.css_value()));
        }
    } else if !parent_is_flex && node.parent_id.is_some() {
        css.push_str("position: absolute;\n");
        css.push_str(&format!("left: {}px;\n", node.x));
        css.push_str(&format!("top: {}px;\n", node.y));
    }

    css.push_str(&format!("width: {}px;\n", node.w));
    css.push_str(&format!("height: {}px;\n", node.h));

    if node.fill.a > 0 {
        css.push_str(&format!("background: {};\n", node.fill.to_css()));
    }
    if let Some(st) = node.stroke {
        if node.stroke_width > 0 && st.a > 0 {
            css.push_str(&format!("border: {}px solid {};\n", node.stroke_width, st.to_css()));
        }
    }

    let eff_radius = match node.kind {
        NodeKind::Avatar | NodeKind::Badge => 9999u16,
        _ => node.radius,
    };
    if eff_radius > 0 {
        css.push_str(&format!("border-radius: {}px;\n", eff_radius));
    }

    if node.shadow {
        css.push_str("box-shadow: 0 8px 20px rgba(15, 23, 42, 0.14);\n");
    }

    if !node.text.is_empty() || matches!(node.kind, NodeKind::Text | NodeKind::Button | NodeKind::Input | NodeKind::Badge | NodeKind::Avatar) {
        css.push_str(&format!("color: {};\n", node.text_color.to_css()));
        css.push_str(&format!("font-size: {}px;\n", node.font_size));
        if node.bold {
            css.push_str("font-weight: 700;\n");
        }
    }

    if node.opacity < 100 {
        css.push_str(&format!("opacity: 0.{:02};\n", node.opacity));
    }

    if let Some(tid) = node.link_target {
        let tname = nodes
            .iter()
            .find(|n| n.id == tid)
            .map(|n| n.name.as_str())
            .unwrap_or("Screen");
        css.push_str(&format!("/* prototype-link: -> {} (#{}) */\n", tname, tid));
    } else if node.link_back {
        css.push_str("/* prototype-link: <- History Back */\n");
    }

    css
}

// ============================================================================
// Preloaded 3-Screen FreeModOS Mobile & Dashboard UI Prototype
// ============================================================================

/// Build the rich showcase 3-screen interactive prototype (`Home` -> `Detail` -> `Settings`).
/// Returns `(nodes, next_id, default_selected_id, default_active_frame_id)`.
pub fn build_starter_prototype() -> (Vec<UiNode>, u32, u32, u32) {
    let mut nodes: Vec<UiNode> = Vec::new();

    // ---- SCREEN 1: Home Screen (id = 1) ----
    let mut home = UiNode::new_frame(1, None, "Home Screen", 40, 48, 390, 680);
    home.fill = ColorRgba::from_hex(0xF8FAFC);
    home.stroke = Some(ColorRgba::from_hex(0x334155));
    home.stroke_width = 2;
    home.radius = 24;
    home.shadow = true;
    home.auto_layout = AutoLayoutMode::Vertical;
    home.gap = 14;
    home.pad_x = 18;
    home.pad_y = 20;
    home.align_items = CrossAlign::Stretch;
    nodes.push(home);

    // 1.1 Top Nav Bar (id = 10, Horizontal Auto-Layout)
    let mut nav = UiNode::new_frame(10, Some(1), "Top Nav Bar", 0, 0, 354, 56);
    nav.fill = ColorRgba::from_hex(0x0F172A);
    nav.stroke = None;
    nav.stroke_width = 0;
    nav.radius = 14;
    nav.shadow = false;
    nav.auto_layout = AutoLayoutMode::Horizontal;
    nav.gap = 12;
    nav.pad_x = 12;
    nav.pad_y = 10;
    nav.align_items = CrossAlign::Center;
    nav.component_tag = Some(String::from("NavBar"));
    nodes.push(nav);

    nodes.push(UiNode {
        id: 11,
        parent_id: Some(10),
        name: String::from("Brand Avatar"),
        kind: NodeKind::Avatar,
        x: 0, y: 0, w: 36, h: 36,
        fill: ColorRgba::from_hex(0x2563EB),
        stroke: Some(ColorRgba::from_hex(0x60A5FA)),
        stroke_width: 2,
        text_color: ColorRgba::WHITE,
        text: String::from("FM"),
        font_size: 13,
        bold: true,
        radius: 18,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 0, pad_y: 0,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: None,
    });

    nodes.push(UiNode {
        id: 12,
        parent_id: Some(10),
        name: String::from("App Title"),
        kind: NodeKind::Text,
        x: 0, y: 0, w: 204, h: 24,
        fill: ColorRgba::TRANSPARENT,
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("FreeModOS Studio"),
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
    });

    nodes.push(UiNode {
        id: 13,
        parent_id: Some(10),
        name: String::from("Version Badge"),
        kind: NodeKind::Badge,
        x: 0, y: 0, w: 64, h: 24,
        fill: ColorRgba::from_hex(0x06B6D4),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::INK,
        text: String::from("PRO"),
        font_size: 12,
        bold: true,
        radius: 12,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 0, pad_y: 0,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: None,
    });

    // 1.2 Hero Banner Card (id = 14)
    nodes.push(UiNode {
        id: 14,
        parent_id: Some(1),
        name: String::from("Hero Dashboard Card"),
        kind: NodeKind::Card,
        x: 0, y: 0, w: 354, h: 112,
        fill: ColorRgba::from_hex(0x2563EB),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("System Health 98% - Native 60 FPS"),
        font_size: 16,
        bold: true,
        radius: 16,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 16,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: Some(String::from("MetricCard")),
    });

    // 1.3 KPI Row (id = 15, Horizontal Auto-Layout)
    let mut kpi_row = UiNode::new_frame(15, Some(1), "KPI Metrics Row", 0, 0, 354, 96);
    kpi_row.fill = ColorRgba::TRANSPARENT;
    kpi_row.stroke = None;
    kpi_row.stroke_width = 0;
    kpi_row.radius = 0;
    kpi_row.shadow = false;
    kpi_row.auto_layout = AutoLayoutMode::Horizontal;
    kpi_row.gap = 12;
    kpi_row.pad_x = 0;
    kpi_row.pad_y = 0;
    kpi_row.align_items = CrossAlign::Stretch;
    nodes.push(kpi_row);

    nodes.push(UiNode {
        id: 16,
        parent_id: Some(15),
        name: String::from("KPI Active Apps"),
        kind: NodeKind::Card,
        x: 0, y: 0, w: 171, h: 96,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xE2E8F0)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("Apps: 54 Live"),
        font_size: 15,
        bold: true,
        radius: 14,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 12, pad_y: 12,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: Some(String::from("MetricCard")),
    });

    nodes.push(UiNode {
        id: 17,
        parent_id: Some(15),
        name: String::from("KPI Memory"),
        kind: NodeKind::Card,
        x: 0, y: 0, w: 171, h: 96,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xE2E8F0)),
        stroke_width: 1,
        text_color: ColorRgba::from_hex(0x059669),
        text: String::from("Latency: 1.2ms"),
        font_size: 15,
        bold: true,
        radius: 14,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 12, pad_y: 12,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: Some(String::from("MetricCard")),
    });

    // 1.4 Quick Search Input (id = 18)
    nodes.push(UiNode {
        id: 18,
        parent_id: Some(1),
        name: String::from("Search Box"),
        kind: NodeKind::Input,
        x: 0, y: 0, w: 354, h: 46,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
        stroke_width: 1,
        text_color: ColorRgba::from_hex(0x64748B),
        text: String::from("Search screens, tokens, flows..."),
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
    });

    // 1.5 Primary CTA Button -> Detail Screen (id = 19, linked to 2)
    nodes.push(UiNode {
        id: 19,
        parent_id: Some(1),
        name: String::from("Open Detail CTA"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 354, h: 50,
        fill: ColorRgba::from_hex(0x2563EB),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("Open Analytics Detail ->"),
        font_size: 15,
        bold: true,
        radius: 12,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 10,
        align_items: CrossAlign::Center,
        link_target: Some(2),
        link_back: false,
        component_tag: Some(String::from("PrimaryButton")),
    });

    // 1.6 Secondary Settings Button -> Settings Screen (id = 20, linked to 3)
    nodes.push(UiNode {
        id: 20,
        parent_id: Some(1),
        name: String::from("Settings Nav Button"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 354, h: 48,
        fill: ColorRgba::from_hex(0xE2E8F0),
        stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("Workspace Settings ->"),
        font_size: 14,
        bold: true,
        radius: 12,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 10,
        align_items: CrossAlign::Center,
        link_target: Some(3),
        link_back: false,
        component_tag: None,
    });

    // 1.7 Footer Note (id = 21)
    nodes.push(UiNode {
        id: 21,
        parent_id: Some(1),
        name: String::from("Prototype Hint"),
        kind: NodeKind::Text,
        x: 0, y: 0, w: 354, h: 24,
        fill: ColorRgba::TRANSPARENT,
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::from_hex(0x64748B),
        text: String::from("Press P to test live interactive flows"),
        font_size: 12,
        bold: false,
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
    });

    // ---- SCREEN 2: Detail Screen (id = 2) ----
    let mut detail = UiNode::new_frame(2, None, "Detail Screen", 510, 48, 390, 680);
    detail.fill = ColorRgba::from_hex(0xF8FAFC);
    detail.stroke = Some(ColorRgba::from_hex(0x334155));
    detail.stroke_width = 2;
    detail.radius = 24;
    detail.shadow = true;
    detail.auto_layout = AutoLayoutMode::Vertical;
    detail.gap = 14;
    detail.pad_x = 18;
    detail.pad_y = 20;
    detail.align_items = CrossAlign::Stretch;
    nodes.push(detail);

    // 2.1 Header Bar (id = 30, Horizontal Auto-Layout)
    let mut dnav = UiNode::new_frame(30, Some(2), "Detail Header", 0, 0, 354, 52);
    dnav.fill = ColorRgba::WHITE;
    dnav.stroke = Some(ColorRgba::from_hex(0xE2E8F0));
    dnav.stroke_width = 1;
    dnav.radius = 12;
    dnav.shadow = false;
    dnav.auto_layout = AutoLayoutMode::Horizontal;
    dnav.gap = 10;
    dnav.pad_x = 10;
    dnav.pad_y = 8;
    dnav.align_items = CrossAlign::Center;
    nodes.push(dnav);

    nodes.push(UiNode {
        id: 31,
        parent_id: Some(30),
        name: String::from("Detail Back Btn"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 80, h: 34,
        fill: ColorRgba::from_hex(0xF1F5F9),
        stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("< Back"),
        font_size: 13,
        bold: true,
        radius: 8,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 8, pad_y: 4,
        align_items: CrossAlign::Center,
        link_target: Some(1),
        link_back: true,
        component_tag: None,
    });

    nodes.push(UiNode {
        id: 32,
        parent_id: Some(30),
        name: String::from("Detail Title"),
        kind: NodeKind::Text,
        x: 0, y: 0, w: 164, h: 24,
        fill: ColorRgba::TRANSPARENT,
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::INK,
        text: String::from("Analytics Detail"),
        font_size: 15,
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
    });

    nodes.push(UiNode {
        id: 33,
        parent_id: Some(30),
        name: String::from("Live Status Badge"),
        kind: NodeKind::Badge,
        x: 0, y: 0, w: 68, h: 24,
        fill: ColorRgba::from_hex(0x10B981),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("LIVE"),
        font_size: 12,
        bold: true,
        radius: 12,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 0, pad_y: 0,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: None,
    });

    // 2.2 Performance Dark Card (id = 34)
    nodes.push(UiNode {
        id: 34,
        parent_id: Some(2),
        name: String::from("Performance Chart Card"),
        kind: NodeKind::Card,
        x: 0, y: 0, w: 354, h: 132,
        fill: ColorRgba::from_hex(0x0F172A),
        stroke: Some(ColorRgba::from_hex(0x1E293B)),
        stroke_width: 1,
        text_color: ColorRgba::from_hex(0x38BDF8),
        text: String::from("Render Throughput: 60.0 FPS / 4.1ms"),
        font_size: 15,
        bold: true,
        radius: 16,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 16,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: Some(String::from("MetricCard")),
    });

    // 2.3 Design Tokens Inspection Card (id = 35)
    nodes.push(UiNode {
        id: 35,
        parent_id: Some(2),
        name: String::from("Tokens Summary Card"),
        kind: NodeKind::Card,
        x: 0, y: 0, w: 354, h: 92,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xE2E8F0)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("Tokens: #2563EB Primary / #06B6D4 Cyan"),
        font_size: 14,
        bold: false,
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
    });

    // 2.4 Review Comment Input (id = 36)
    nodes.push(UiNode {
        id: 36,
        parent_id: Some(2),
        name: String::from("Review Note Input"),
        kind: NodeKind::Input,
        x: 0, y: 0, w: 354, h: 46,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
        stroke_width: 1,
        text_color: ColorRgba::from_hex(0x64748B),
        text: String::from("Leave design handoff note..."),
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
    });

    // 2.5 Button -> Settings Screen (id = 37, linked to 3)
    nodes.push(UiNode {
        id: 37,
        parent_id: Some(2),
        name: String::from("Go to Settings CTA"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 354, h: 50,
        fill: ColorRgba::from_hex(0x06B6D4),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::INK,
        text: String::from("Configure Settings ->"),
        font_size: 15,
        bold: true,
        radius: 12,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 10,
        align_items: CrossAlign::Center,
        link_target: Some(3),
        link_back: false,
        component_tag: Some(String::from("PrimaryButton")),
    });

    // 2.6 Button -> Home Screen (id = 38, linked to 1)
    nodes.push(UiNode {
        id: 38,
        parent_id: Some(2),
        name: String::from("Return Home Button"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 354, h: 46,
        fill: ColorRgba::from_hex(0x2563EB),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("Return to Home Screen"),
        font_size: 14,
        bold: true,
        radius: 12,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 10,
        align_items: CrossAlign::Center,
        link_target: Some(1),
        link_back: false,
        component_tag: None,
    });

    // ---- SCREEN 3: Settings Screen (id = 3) ----
    let mut settings = UiNode::new_frame(3, None, "Settings Screen", 980, 48, 390, 680);
    settings.fill = ColorRgba::from_hex(0xF8FAFC);
    settings.stroke = Some(ColorRgba::from_hex(0x334155));
    settings.stroke_width = 2;
    settings.radius = 24;
    settings.shadow = true;
    settings.auto_layout = AutoLayoutMode::Vertical;
    settings.gap = 14;
    settings.pad_x = 18;
    settings.pad_y = 20;
    settings.align_items = CrossAlign::Stretch;
    nodes.push(settings);

    // 3.1 Settings Header (id = 40, Horizontal Auto-Layout)
    let mut snav = UiNode::new_frame(40, Some(3), "Settings Header", 0, 0, 354, 52);
    snav.fill = ColorRgba::WHITE;
    snav.stroke = Some(ColorRgba::from_hex(0xE2E8F0));
    snav.stroke_width = 1;
    snav.radius = 12;
    snav.shadow = false;
    snav.auto_layout = AutoLayoutMode::Horizontal;
    snav.gap = 10;
    snav.pad_x = 10;
    snav.pad_y = 8;
    snav.align_items = CrossAlign::Center;
    nodes.push(snav);

    nodes.push(UiNode {
        id: 41,
        parent_id: Some(40),
        name: String::from("Settings Back Btn"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 80, h: 34,
        fill: ColorRgba::from_hex(0xF1F5F9),
        stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("< Back"),
        font_size: 13,
        bold: true,
        radius: 8,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 8, pad_y: 4,
        align_items: CrossAlign::Center,
        link_target: Some(1),
        link_back: true,
        component_tag: None,
    });

    nodes.push(UiNode {
        id: 42,
        parent_id: Some(40),
        name: String::from("Settings Title"),
        kind: NodeKind::Text,
        x: 0, y: 0, w: 196, h: 24,
        fill: ColorRgba::TRANSPARENT,
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::INK,
        text: String::from("Workspace Settings"),
        font_size: 15,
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
    });

    nodes.push(UiNode {
        id: 43,
        parent_id: Some(40),
        name: String::from("Profile Avatar"),
        kind: NodeKind::Avatar,
        x: 0, y: 0, w: 34, h: 34,
        fill: ColorRgba::from_hex(0x7C3AED),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("UX"),
        font_size: 12,
        bold: true,
        radius: 17,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 0, pad_y: 0,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: None,
    });

    // 3.2 Workspace Name Input (id = 44)
    nodes.push(UiNode {
        id: 44,
        parent_id: Some(3),
        name: String::from("Workspace Input"),
        kind: NodeKind::Input,
        x: 0, y: 0, w: 354, h: 48,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xCBD5E1)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("Workspace: FreeModOS Design System"),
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
    });

    // 3.3 Auto-Layout & Token Config Card (id = 45)
    nodes.push(UiNode {
        id: 45,
        parent_id: Some(3),
        name: String::from("Design System Card"),
        kind: NodeKind::Card,
        x: 0, y: 0, w: 354, h: 110,
        fill: ColorRgba::WHITE,
        stroke: Some(ColorRgba::from_hex(0xE2E8F0)),
        stroke_width: 1,
        text_color: ColorRgba::INK,
        text: String::from("Auto-Layout: 8px Grid | CSS Export ON"),
        font_size: 14,
        bold: true,
        radius: 14,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 14, pad_y: 14,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: None,
    });

    // 3.4 License Badge (id = 46)
    nodes.push(UiNode {
        id: 46,
        parent_id: Some(3),
        name: String::from("Status Pill"),
        kind: NodeKind::Badge,
        x: 0, y: 0, w: 220, h: 30,
        fill: ColorRgba::from_hex(0x10B981),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("Synced | MIT Licensed"),
        font_size: 13,
        bold: true,
        radius: 15,
        shadow: false,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 10, pad_y: 4,
        align_items: CrossAlign::Start,
        link_target: None,
        link_back: false,
        component_tag: None,
    });

    // 3.5 Save & Return Home Button (id = 47, linked to 1)
    nodes.push(UiNode {
        id: 47,
        parent_id: Some(3),
        name: String::from("Save Settings CTA"),
        kind: NodeKind::Button,
        x: 0, y: 0, w: 354, h: 52,
        fill: ColorRgba::from_hex(0x10B981),
        stroke: None,
        stroke_width: 0,
        text_color: ColorRgba::WHITE,
        text: String::from("Save & Return Home"),
        font_size: 15,
        bold: true,
        radius: 12,
        shadow: true,
        opacity: 100,
        visible: true,
        auto_layout: AutoLayoutMode::None,
        gap: 0, pad_x: 16, pad_y: 10,
        align_items: CrossAlign::Center,
        link_target: Some(1),
        link_back: false,
        component_tag: Some(String::from("PrimaryButton")),
    });

    recompute_auto_layout(&mut nodes);
    // Default selected: Open Detail CTA (id = 19) so CSS inspector + prototype link shine immediately!
    (nodes, 60, 19, 1)
}
