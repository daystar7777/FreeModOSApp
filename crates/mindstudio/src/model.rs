//! Pure data model for MindStudio Pro (`no_std + alloc`, zero-float).
//!
//! Stores a rooted mindmap tree with color-coded branches, priority badges (`P1..P3`),
//! progress percentages (`0..=100%`), collapsible subtrees, notes, 4 layout modes,
//! and 5 cohesive visual themes.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use gui_core::Color;

pub const MAX_NODES_LIMIT: usize = 256;
pub const MAX_LABEL_LEN: usize = 96;
pub const MAX_NOTE_LEN: usize = 512;

/// Four automatic diagram layout algorithms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutMode {
    Radial,
    LogicRight,
    OrgDown,
    Fishbone,
}

impl LayoutMode {
    #[cfg(test)]
    pub const ALL: [LayoutMode; 4] = [
        LayoutMode::Radial,
        LayoutMode::LogicRight,
        LayoutMode::OrgDown,
        LayoutMode::Fishbone,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Radial => "radial",
            Self::LogicRight => "logic_right",
            Self::OrgDown => "org_down",
            Self::Fishbone => "fishbone",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "logic_right" | "logic" => Self::LogicRight,
            "org_down" | "org" => Self::OrgDown,
            "fishbone" | "ishikawa" => Self::Fishbone,
            _ => Self::Radial,
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Radial => "Radial",
            Self::LogicRight => "Logic",
            Self::OrgDown => "Org",
            Self::Fishbone => "Fishbone",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Radial => "Radial Mindmap",
            Self::LogicRight => "Logic Tree Right",
            Self::OrgDown => "Org Chart Down",
            Self::Fishbone => "Fishbone / Ishikawa",
        }
    }
}

/// Five visual themes for canvas, cards, connectors, and chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeId {
    MidnightNeon,
    OceanSlate,
    ForestMint,
    PaperLight,
    WarmAmber,
}

impl ThemeId {
    pub const ALL: [ThemeId; 5] = [
        ThemeId::MidnightNeon,
        ThemeId::OceanSlate,
        ThemeId::ForestMint,
        ThemeId::PaperLight,
        ThemeId::WarmAmber,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MidnightNeon => "midnight_neon",
            Self::OceanSlate => "ocean_slate",
            Self::ForestMint => "forest_mint",
            Self::PaperLight => "paper_light",
            Self::WarmAmber => "warm_amber",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s {
            "ocean_slate" | "ocean" => Self::OceanSlate,
            "forest_mint" | "forest" => Self::ForestMint,
            "paper_light" | "paper" => Self::PaperLight,
            "warm_amber" | "amber" => Self::WarmAmber,
            _ => Self::MidnightNeon,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::MidnightNeon => "Midnight Neon",
            Self::OceanSlate => "Ocean Slate",
            Self::ForestMint => "Forest Mint",
            Self::PaperLight => "Paper Light",
            Self::WarmAmber => "Warm Amber",
        }
    }

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::MidnightNeon => "Neon",
            Self::OceanSlate => "Ocean",
            Self::ForestMint => "Mint",
            Self::PaperLight => "Paper",
            Self::WarmAmber => "Amber",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            Self::MidnightNeon => Self::OceanSlate,
            Self::OceanSlate => Self::ForestMint,
            Self::ForestMint => Self::PaperLight,
            Self::PaperLight => Self::WarmAmber,
            Self::WarmAmber => Self::MidnightNeon,
        }
    }

    pub const fn palette(self) -> ThemePalette {
        match self {
            Self::MidnightNeon => ThemePalette {
                chrome_bg: 0x0E1526,
                ribbon2_bg: 0x131C33,
                panel_bg: 0x10182B,
                panel_hdr: 0x18233D,
                canvas_bg: 0x090E1B,
                grid_dot: 0x1E2C4A,
                node_bg: 0x162038,
                root_bg: 0x1D2E55,
                border: 0x2B3B5E,
                btn_bg: 0x1A2642,
                btn_hover: 0x26375E,
                btn_active: 0x0EA5E9,
                btn_active_fg: 0x041220,
                input_bg: 0x0B1222,
                text: 0xEEF4FF,
                muted: 0x8BA0C4,
                accent: 0x38BDF8,
                search_ring: 0xFACC15,
                branches: [0x38BDF8, 0xC084FC, 0x34D399, 0xFBBF24, 0xFB7185, 0x60A5FA],
                is_light: false,
            },
            Self::OceanSlate => ThemePalette {
                chrome_bg: 0x102030,
                ribbon2_bg: 0x162B40,
                panel_bg: 0x122436,
                panel_hdr: 0x1B334B,
                canvas_bg: 0x0C1926,
                grid_dot: 0x1F3B54,
                node_bg: 0x183047,
                root_bg: 0x1E4266,
                border: 0x2F5273,
                btn_bg: 0x1D3752,
                btn_hover: 0x2A4D70,
                btn_active: 0x2DD4BF,
                btn_active_fg: 0x052124,
                input_bg: 0x0D1B2A,
                text: 0xEBF5FF,
                muted: 0x8EB0CC,
                accent: 0x2DD4BF,
                search_ring: 0xFDE047,
                branches: [0x2DD4BF, 0x60A5FA, 0x818CF8, 0xF472B6, 0xFB923C, 0x4ADE80],
                is_light: false,
            },
            Self::ForestMint => ThemePalette {
                chrome_bg: 0x0F1F1A,
                ribbon2_bg: 0x152B24,
                panel_bg: 0x11241E,
                panel_hdr: 0x1A362D,
                canvas_bg: 0x0A1713,
                grid_dot: 0x1E3D33,
                node_bg: 0x173028,
                root_bg: 0x1D473A,
                border: 0x2C5447,
                btn_bg: 0x1B382F,
                btn_hover: 0x285245,
                btn_active: 0x34D399,
                btn_active_fg: 0x052117,
                input_bg: 0x0B1A15,
                text: 0xECFDF5,
                muted: 0x86B8A6,
                accent: 0x34D399,
                search_ring: 0xFACC15,
                branches: [0x34D399, 0xA3E635, 0x2DD4BF, 0xFBBF24, 0x60A5FA, 0xFB7185],
                is_light: false,
            },
            Self::PaperLight => ThemePalette {
                chrome_bg: 0xEEF2F7,
                ribbon2_bg: 0xE4EAF2,
                panel_bg: 0xF4F7FB,
                panel_hdr: 0xE2E8F0,
                canvas_bg: 0xFAFBFD,
                grid_dot: 0xCBD5E1,
                node_bg: 0xFFFFFF,
                root_bg: 0x1E293B,
                border: 0xCBD5E1,
                btn_bg: 0xFFFFFF,
                btn_hover: 0xDBEAFE,
                btn_active: 0x2563EB,
                btn_active_fg: 0xFFFFFF,
                input_bg: 0xFFFFFF,
                text: 0x0F172A,
                muted: 0x64748B,
                accent: 0x2563EB,
                search_ring: 0xD97706,
                branches: [0x0284C7, 0x7C3AED, 0x059669, 0xD97706, 0xE11D48, 0x2563EB],
                is_light: true,
            },
            Self::WarmAmber => ThemePalette {
                chrome_bg: 0x211812,
                ribbon2_bg: 0x2B2017,
                panel_bg: 0x241B14,
                panel_hdr: 0x36281E,
                canvas_bg: 0x18120D,
                grid_dot: 0x423124,
                node_bg: 0x2E2219,
                root_bg: 0x4A321F,
                border: 0x57402E,
                btn_bg: 0x36271C,
                btn_hover: 0x4C3727,
                btn_active: 0xF59E0B,
                btn_active_fg: 0x1F1306,
                input_bg: 0x1A130E,
                text: 0xFEF3C7,
                muted: 0xC4A484,
                accent: 0xF59E0B,
                search_ring: 0x38BDF8,
                branches: [0xF59E0B, 0xFB7185, 0x34D399, 0x38BDF8, 0xA78BFA, 0xFBBF24],
                is_light: false,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub chrome_bg: u32,
    pub ribbon2_bg: u32,
    pub panel_bg: u32,
    pub panel_hdr: u32,
    pub canvas_bg: u32,
    pub grid_dot: u32,
    pub node_bg: u32,
    pub root_bg: u32,
    pub border: u32,
    pub btn_bg: u32,
    pub btn_hover: u32,
    pub btn_active: u32,
    pub btn_active_fg: u32,
    pub input_bg: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub search_ring: u32,
    pub branches: [u32; 6],
    pub is_light: bool,
}

impl ThemePalette {
    #[inline]
    pub const fn col(xrgb: u32) -> Color {
        Color::from_xrgb_u32(xrgb)
    }

    #[inline]
    pub const fn branch_xrgb(&self, idx: u8) -> u32 {
        self.branches[(idx as usize) % 6]
    }
}

pub const BRANCH_COLOR_NAMES: [&str; 6] = ["Cyan", "Violet", "Emerald", "Amber", "Rose", "Sky"];

/// Topic priority tag (`None`, `P1`, `P2`, `P3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    None,
    P1,
    P2,
    P3,
}

impl Priority {
    pub const ALL: [Priority; 4] = [Priority::None, Priority::P1, Priority::P2, Priority::P3];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::P1 => "P1",
            Self::P2 => "P2",
            Self::P3 => "P3",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim() {
            "P1" | "p1" | "1" => Self::P1,
            "P2" | "p2" | "2" => Self::P2,
            "P3" | "p3" | "3" => Self::P3,
            _ => Self::None,
        }
    }

    pub const fn badge_xrgb(self) -> u32 {
        match self {
            Self::None => 0x475569,
            Self::P1 => 0xEF4444,
            Self::P2 => 0xF59E0B,
            Self::P3 => 0x3B82F6,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MindNode {
    pub id: u32,
    pub parent_id: Option<u32>,
    pub label: String,
    pub note: String,
    pub color_idx: u8,
    pub priority: Priority,
    /// `0..=100` (`100` renders as `Done`).
    pub progress: u8,
    pub collapsed: bool,
    pub children: Vec<u32>,
}

/// Flattened outline entry produced iteratively without recursion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutlineRow {
    pub id: u32,
    pub depth: u8,
    pub has_children: bool,
    pub collapsed: bool,
    pub color_idx: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MindMap {
    pub title: String,
    pub layout: LayoutMode,
    pub theme: ThemeId,
    pub root_id: u32,
    pub next_id: u32,
    pub nodes: Vec<MindNode>,
}

impl MindMap {
    /// Preloaded rich 14-node FreeModOS v0.6 Product Roadmap Mindmap.
    pub fn preset_freemodos_roadmap() -> Self {
        let mut map = Self {
            title: String::from("FreeModOS v0.6 Roadmap"),
            layout: LayoutMode::Radial,
            theme: ThemeId::MidnightNeon,
            root_id: 1,
            next_id: 2,
            nodes: vec![MindNode {
                id: 1,
                parent_id: None,
                label: String::from("FreeModOS v0.6"),
                note: String::from(
                    "Zero-float native Rust OS release unifying Studio apps, UpGet packages, AI Semantic UI, and hardened microkernel.",
                ),
                color_idx: 0,
                priority: Priority::P1,
                progress: 88,
                collapsed: false,
                children: Vec::new(),
            }],
        };

        // Branch 1: Native Studio (4 nodes total in branch)
        let b1 = map.insert_node(
            1,
            "Native Studio",
            "MIT-licensed uitk creative & productivity suite on 64 KiB stack",
            0,
            Priority::P1,
            90,
        );
        map.insert_node(
            b1,
            "MindStudio Pro",
            "4 layouts (Radial/Logic/Org/Fishbone) + OPML/Mermaid/SVG/PNG/PDF",
            0,
            Priority::P1,
            100,
        );
        map.insert_node(
            b1,
            "DotStudio & Icon",
            "Pixel animation, GIF spritesheets, and multi-size ICO/ICNS export",
            0,
            Priority::P2,
            85,
        );
        map.insert_node(
            b1,
            "ShotCraft Studio",
            "Annotated screenshots, blur redaction, and vector PDF handoff",
            0,
            Priority::P2,
            75,
        );

        // Branch 2: UpGet Ecosystem (3 nodes total in branch)
        let b2 = map.insert_node(
            1,
            "UpGet Ecosystem",
            "Declarative package manager & cryptographically signed FMP store",
            1,
            Priority::P1,
            95,
        );
        map.insert_node(
            b2,
            "Recipe Catalog",
            "Curated multi-source install recipes with SHA-256 verification",
            1,
            Priority::P1,
            100,
        );
        map.insert_node(
            b2,
            "Hybrid PQC FMP",
            "Ed25519 + ML-DSA-65 dual signatures for post-quantum trust",
            1,
            Priority::P1,
            90,
        );

        // Branch 3: AI Agents (3 nodes total in branch)
        let b3 = map.insert_node(
            1,
            "AI Agents",
            "OS-native structured automation without brittle screen scraping",
            2,
            Priority::P1,
            85,
        );
        map.insert_node(
            b3,
            "Semantic UI Bus",
            "Zero-coordinate fmos-bus ui-tree inspection and ui-act dispatch",
            2,
            Priority::P1,
            100,
        );
        map.insert_node(
            b3,
            "AgentHub Studio",
            "Multi-step local assistant workflows with Markdown & PDF logs",
            2,
            Priority::P2,
            70,
        );

        // Branch 4: OS Kernel (3 nodes total in branch)
        let b4 = map.insert_node(
            1,
            "OS Kernel",
            "Deterministic x86_64 bare-metal compositor & capability isolation",
            3,
            Priority::P2,
            80,
        );
        map.insert_node(
            b4,
            "Zero-Float SHM",
            "Pure-integer compositor surfaces with 0-IPC FNV-1a dedup",
            3,
            Priority::P1,
            100,
        );
        map.insert_node(
            b4,
            "Cap Sandbox",
            "Least-privilege home-files scoping and audited IPC channels",
            3,
            Priority::P3,
            60,
        );

        // Total: 1 root + 4 branches + (3 + 2 + 2 + 2) children = 14 nodes.
        map
    }

    pub fn insert_node(
        &mut self,
        parent_id: u32,
        label: &str,
        note: &str,
        color_idx: u8,
        priority: Priority,
        progress: u8,
    ) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let node = MindNode {
            id,
            parent_id: Some(parent_id),
            label: sanitize_single_line(label, MAX_LABEL_LEN),
            note: truncate_utf8(note, MAX_NOTE_LEN),
            color_idx: color_idx % 6,
            priority,
            progress: progress.min(100),
            collapsed: false,
            children: Vec::new(),
        };
        self.nodes.push(node);
        if let Some(parent) = self.node_mut(parent_id) {
            parent.children.push(id);
        }
        id
    }

    #[inline]
    pub fn node(&self, id: u32) -> Option<&MindNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    #[inline]
    pub fn node_mut(&mut self, id: u32) -> Option<&mut MindNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Compute depth of `id` (`0` for root) iteratively.
    pub fn depth_of(&self, id: u32) -> u8 {
        let mut cur = id;
        let mut d: u8 = 0;
        for _ in 0..64 {
            match self.node(cur).and_then(|n| n.parent_id) {
                Some(pid) => {
                    d = d.saturating_add(1);
                    cur = pid;
                }
                None => break,
            }
        }
        d
    }

    /// Add a new child under `parent_id`; unfolds `parent_id` if collapsed.
    pub fn add_child(&mut self, parent_id: u32, label: &str) -> Option<u32> {
        if self.nodes.len() >= MAX_NODES_LIMIT {
            return None;
        }
        let parent = self.node(parent_id)?;
        let color_idx = if parent_id == self.root_id {
            (parent.children.len() % 6) as u8
        } else {
            parent.color_idx
        };
        if let Some(p) = self.node_mut(parent_id) {
            p.collapsed = false;
        }
        let id = self.insert_node(parent_id, label, "", color_idx, Priority::None, 0);
        Some(id)
    }

    /// Add a sibling immediately after `node_id` (or child if `node_id` is root).
    pub fn add_sibling(&mut self, node_id: u32, label: &str) -> Option<u32> {
        if self.nodes.len() >= MAX_NODES_LIMIT {
            return None;
        }
        let node = self.node(node_id)?;
        let Some(parent_id) = node.parent_id else {
            return self.add_child(self.root_id, label);
        };
        let parent_is_root = parent_id == self.root_id;
        let sibling_color = if parent_is_root {
            let count = self.node(parent_id).map(|p| p.children.len()).unwrap_or(0);
            (count % 6) as u8
        } else {
            node.color_idx
        };

        let new_id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.nodes.push(MindNode {
            id: new_id,
            parent_id: Some(parent_id),
            label: sanitize_single_line(label, MAX_LABEL_LEN),
            note: String::new(),
            color_idx: sibling_color,
            priority: Priority::None,
            progress: 0,
            collapsed: false,
            children: Vec::new(),
        });

        if let Some(parent) = self.node_mut(parent_id) {
            parent.collapsed = false;
            if let Some(pos) = parent.children.iter().position(|&c| c == node_id) {
                parent.children.insert(pos + 1, new_id);
            } else {
                parent.children.push(new_id);
            }
        }
        Some(new_id)
    }

    /// Delete `node_id` and its entire descendant subtree iteratively. Root cannot be deleted.
    /// Returns the new suggested selection (previous sibling or parent).
    pub fn delete_subtree(&mut self, node_id: u32) -> Option<u32> {
        if node_id == self.root_id {
            return None;
        }
        let parent_id = self.node(node_id)?.parent_id?;

        // Collect all descendant IDs using an explicit heap stack.
        let mut to_remove = Vec::new();
        let mut stack = vec![node_id];
        while let Some(cur) = stack.pop() {
            to_remove.push(cur);
            if let Some(n) = self.node(cur) {
                for &ch in &n.children {
                    stack.push(ch);
                }
            }
        }

        let mut next_sel = parent_id;
        if let Some(parent) = self.node_mut(parent_id) {
            if let Some(pos) = parent.children.iter().position(|&c| c == node_id) {
                parent.children.remove(pos);
                if !parent.children.is_empty() {
                    let idx = pos.min(parent.children.len() - 1);
                    next_sel = parent.children[idx];
                }
            }
        }

        self.nodes.retain(|n| !to_remove.contains(&n.id));
        Some(next_sel)
    }

    /// Re-order `node_id` one slot earlier (`delta = -1`) or later (`delta = 1`) among siblings.
    pub fn reorder_sibling(&mut self, node_id: u32, move_up: bool) -> bool {
        let Some(parent_id) = self.node(node_id).and_then(|n| n.parent_id) else {
            return false;
        };
        let Some(parent) = self.node_mut(parent_id) else {
            return false;
        };
        let Some(pos) = parent.children.iter().position(|&c| c == node_id) else {
            return false;
        };
        if move_up {
            if pos == 0 {
                return false;
            }
            parent.children.swap(pos, pos - 1);
            true
        } else {
            if pos + 1 >= parent.children.len() {
                return false;
            }
            parent.children.swap(pos, pos + 1);
            true
        }
    }

    /// Toggle collapse/expand on `node_id` if it has children.
    pub fn toggle_collapse(&mut self, node_id: u32) -> bool {
        let Some(n) = self.node_mut(node_id) else {
            return false;
        };
        if n.children.is_empty() {
            return false;
        }
        n.collapsed = !n.collapsed;
        true
    }

    /// Expand all nodes (or collapse all depth >= 1 branches).
    pub fn set_all_collapsed(&mut self, collapsed: bool) {
        let root = self.root_id;
        for n in &mut self.nodes {
            if n.id == root {
                n.collapsed = false;
            } else if !n.children.is_empty() {
                n.collapsed = collapsed;
            }
        }
    }

    /// Ensure all ancestors of `node_id` are expanded so `node_id` is visible.
    pub fn reveal_node(&mut self, node_id: u32) {
        let mut ancestors = Vec::new();
        let mut cur = node_id;
        for _ in 0..64 {
            match self.node(cur).and_then(|n| n.parent_id) {
                Some(pid) => {
                    ancestors.push(pid);
                    cur = pid;
                }
                None => break,
            }
        }
        for aid in ancestors {
            if let Some(n) = self.node_mut(aid) {
                n.collapsed = false;
            }
        }
    }

    /// Propagate a branch color to `node_id` and its entire subtree.
    pub fn set_branch_color(&mut self, node_id: u32, color_idx: u8) {
        let col = color_idx % 6;
        let mut stack = vec![node_id];
        let mut ids = Vec::new();
        while let Some(cur) = stack.pop() {
            ids.push(cur);
            if let Some(n) = self.node(cur) {
                for &ch in &n.children {
                    stack.push(ch);
                }
            }
        }
        for id in ids {
            if let Some(n) = self.node_mut(id) {
                n.color_idx = col;
            }
        }
    }

    /// Count all descendants (excluding self) iteratively.
    pub fn descendant_count(&self, node_id: u32) -> usize {
        let mut count = 0usize;
        let mut stack = Vec::new();
        if let Some(n) = self.node(node_id) {
            for &ch in &n.children {
                stack.push(ch);
            }
        }
        while let Some(cur) = stack.pop() {
            count += 1;
            if let Some(n) = self.node(cur) {
                for &ch in &n.children {
                    stack.push(ch);
                }
            }
        }
        count
    }

    /// Average completion percentage across all nodes (`0..=100`).
    pub fn average_progress(&self) -> u8 {
        if self.nodes.is_empty() {
            return 0;
        }
        let sum: u32 = self.nodes.iter().map(|n| n.progress as u32).sum();
        (sum / self.nodes.len() as u32).min(100) as u8
    }

    /// Build visible outline rows in pre-order DFS iteratively (respecting `collapsed`).
    pub fn visible_outline(&self) -> Vec<OutlineRow> {
        let mut rows = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<(u32, u8)> = vec![(self.root_id, 0)];
        while let Some((id, depth)) = stack.pop() {
            let Some(n) = self.node(id) else { continue };
            rows.push(OutlineRow {
                id: n.id,
                depth,
                has_children: !n.children.is_empty(),
                collapsed: n.collapsed,
                color_idx: n.color_idx,
            });
            if !n.collapsed {
                for &ch in n.children.iter().rev() {
                    stack.push((ch, depth.saturating_add(1)));
                }
            }
        }
        rows
    }

    /// Build ALL node IDs in pre-order DFS iteratively (ignoring `collapsed`), for exports/search.
    pub fn all_preorder(&self) -> Vec<(u32, u8)> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<(u32, u8)> = vec![(self.root_id, 0)];
        while let Some((id, depth)) = stack.pop() {
            let Some(n) = self.node(id) else { continue };
            out.push((n.id, depth));
            for &ch in n.children.iter().rev() {
                stack.push((ch, depth.saturating_add(1)));
            }
        }
        out
    }

    /// Case-insensitive ASCII substring search across labels and notes in pre-order.
    pub fn search_matches(&self, query: &str) -> Vec<u32> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (id, _) in self.all_preorder() {
            if let Some(n) = self.node(id) {
                if contains_icase(&n.label, q) || contains_icase(&n.note, q) {
                    out.push(id);
                }
            }
        }
        out
    }
}

pub fn contains_icase(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let hb: Vec<u8> = haystack
        .as_bytes()
        .iter()
        .map(|b| b.to_ascii_lowercase())
        .collect();
    let nb: Vec<u8> = needle
        .as_bytes()
        .iter()
        .map(|b| b.to_ascii_lowercase())
        .collect();
    if nb.len() > hb.len() {
        return false;
    }
    hb.windows(nb.len()).any(|w| w == nb.as_slice())
}

pub fn sanitize_single_line(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        let mapped = match ch {
            '\n' | '\r' | '\t' => ' ',
            c if (c as u32) < 0x20 || (c as u32) == 0x7F => continue,
            c => c,
        };
        if out.len() + mapped.len_utf8() > max_bytes {
            break;
        }
        out.push(mapped);
    }
    out
}

pub fn truncate_utf8(s: &str, max_bytes: usize) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if (ch as u32) < 0x20 && ch != '\n' && ch != '\t' {
            continue;
        }
        if out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    out
}

/// Visual char width approximation (UTF-8 aware, zero float).
pub fn approx_text_px(s: &str, char_w: i32) -> i32 {
    let mut px = 0i32;
    for ch in s.chars() {
        let w = if (ch as u32) >= 0x1100 {
            char_w + (char_w / 2)
        } else {
            char_w
        };
        px = px.saturating_add(w);
    }
    px
}
