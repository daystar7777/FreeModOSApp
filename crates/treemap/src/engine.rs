//! Core TreeMap application state, layout geometry, hit-testing, navigation, and actions.
//! Pure `no_std + alloc` integer arithmetic (compiles on host tests and bare-metal FreeModOS).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use crate::layout_tm::{TreemapLayout, MAX_TREEMAP_DEPTH};
use crate::scanner::{format_bytes, format_pct, format_permille, DiskTree, ExtStat};
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use app_semantic::{
    parse_adjust_delta, verb_eq, LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL,
};

pub const WIN_X: i32 = 92;
pub const WIN_Y: i32 = 48;
pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 580;
pub const TITLEBAR_H: i32 = 32;

pub const VISIBLE_TREE_ROWS: usize = 7;
pub const VISIBLE_EXT_ROWS_SPLIT: usize = 7;
pub const VISIBLE_LARGEST_ROWS: usize = 15;
pub const VISIBLE_EXT_ROWS_FULL: usize = 14;
pub const MAX_LARGEST_FILES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewTab {
    TreemapTree,
    LargestFiles,
    Extensions,
}

impl ViewTab {
    pub const ALL: [ViewTab; 3] = [
        ViewTab::TreemapTree,
        ViewTab::LargestFiles,
        ViewTab::Extensions,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ViewTab::TreemapTree => "Treemap + Tree",
            ViewTab::LargestFiles => "Largest Files",
            ViewTab::Extensions => "Extensions",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            ViewTab::TreemapTree => "treemap",
            ViewTab::LargestFiles => "largest",
            ViewTab::Extensions => "extensions",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            ViewTab::TreemapTree => ViewTab::LargestFiles,
            ViewTab::LargestFiles => ViewTab::Extensions,
            ViewTab::Extensions => ViewTab::TreemapTree,
        }
    }

    pub const fn prev(self) -> Self {
        match self {
            ViewTab::TreemapTree => ViewTab::Extensions,
            ViewTab::LargestFiles => ViewTab::TreemapTree,
            ViewTab::Extensions => ViewTab::LargestFiles,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    SizeDesc,
    SizeAsc,
    NameAsc,
    FilesDesc,
}

impl SortMode {
    pub const fn as_str(self) -> &'static str {
        match self {
            SortMode::SizeDesc => "size_desc",
            SortMode::SizeAsc => "size_asc",
            SortMode::NameAsc => "name",
            SortMode::FilesDesc => "files",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let t = s.trim();
        if verb_eq(t, "size_desc") || verb_eq(t, "size") || verb_eq(t, "desc") {
            Some(SortMode::SizeDesc)
        } else if verb_eq(t, "size_asc") || verb_eq(t, "asc") {
            Some(SortMode::SizeAsc)
        } else if verb_eq(t, "name") || verb_eq(t, "name_asc") || verb_eq(t, "alpha") {
            Some(SortMode::NameAsc)
        } else if verb_eq(t, "files") || verb_eq(t, "files_desc") || verb_eq(t, "count") {
            Some(SortMode::FilesDesc)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Csv,
    Json,
    Text,
}

impl ExportFormat {
    pub const fn ext(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Json => "json",
            ExportFormat::Text => "txt",
        }
    }

    pub const fn path(self) -> &'static str {
        match self {
            ExportFormat::Csv => "/home/treemap_report.csv",
            ExportFormat::Json => "/home/treemap_report.json",
            ExportFormat::Text => "/home/treemap_report.txt",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let t = s.trim();
        if t.is_empty() || verb_eq(t, "json") {
            Some(ExportFormat::Json)
        } else if verb_eq(t, "csv") {
            Some(ExportFormat::Csv)
        } else if verb_eq(t, "text") || verb_eq(t, "txt") {
            Some(ExportFormat::Text)
        } else {
            None
        }
    }
}

/// Deterministic layout geometry shared by renderer, hit-testing, and OS-native semantic tree.
pub mod layout {
    use super::{ViewTab, TITLEBAR_H, WIN_H, WIN_W};
    use gui_core::Rect;

    pub const W: i32 = WIN_W as i32;
    pub const H: i32 = WIN_H as i32;

    /// Reserved non-overlapping titlebar rect for root `NID_APP_CTL` (`Role::Command`).
    pub const APP_CTL: Rect = Rect::from_xywh(0, 0, W, TITLEBAR_H);

    pub const TOOLBAR: Rect = Rect::new(1, TITLEBAR_H, W - 1, 68);
    pub const BTN_RESCAN: Rect = Rect::from_xywh(10, 38, 96, 24);
    pub const BTN_UP: Rect = Rect::from_xywh(112, 38, 74, 24);
    pub const BTN_RESET: Rect = Rect::from_xywh(192, 38, 78, 24);

    pub const TAB_BAR: Rect = Rect::from_xywh(280, 37, 314, 26);
    pub const TAB_TREEMAP: Rect = Rect::from_xywh(282, 39, 120, 22);
    pub const TAB_LARGEST: Rect = Rect::from_xywh(404, 39, 98, 22);
    pub const TAB_EXTENSIONS: Rect = Rect::from_xywh(504, 39, 88, 22);

    pub const CHK_LABELS: Rect = Rect::from_xywh(604, 38, 100, 24);
    pub const CHK_CUSHION: Rect = Rect::from_xywh(708, 38, 124, 24);

    pub const BREADCRUMB_BAR: Rect = Rect::new(1, 68, W - 1, 94);
    pub const BREADCRUMB_TEXT: Rect = Rect::new(12, 70, 728, 92);
    pub const BTN_DRILL: Rect = Rect::from_xywh(734, 71, 96, 20);

    // Split View (Treemap + Tree)
    pub const TREE_PANEL: Rect = Rect::new(10, 98, 532, 292);
    pub const TREE_HEADER: Rect = Rect::new(11, 99, 531, 121);
    pub const TREE_ROW_TOP: i32 = 122;
    pub const TREE_ROW_H: i32 = 24;

    pub const EXT_PANEL: Rect = Rect::new(540, 98, 830, 292);
    pub const EXT_HEADER: Rect = Rect::new(541, 99, 829, 121);
    pub const EXT_ROW_TOP: i32 = 122;
    pub const EXT_ROW_H: i32 = 24;

    // Cushion treemap canvas (~44% of 580px window height)
    pub const TREEMAP_PANEL: Rect = Rect::new(10, 298, 830, 550);
    pub const TREEMAP_HEADER: Rect = Rect::new(11, 299, 829, 317);
    pub const TREEMAP_CANVAS: Rect = Rect::new(12, 318, 828, 548);

    // Largest Files View
    pub const LARGEST_PANEL: Rect = Rect::new(10, 98, 830, 550);
    pub const LARGEST_SUMMARY: Rect = Rect::new(11, 99, 829, 125);
    pub const LARGEST_HEADER: Rect = Rect::new(11, 125, 829, 147);
    pub const LARGEST_ROW_TOP: i32 = 149;
    pub const LARGEST_ROW_H: i32 = 26;

    // Extensions View
    pub const EXT_DIST_PANEL: Rect = Rect::new(10, 98, 830, 152);
    pub const EXT_DIST_BAR: Rect = Rect::new(20, 120, 820, 142);
    pub const EXT_FULL_PANEL: Rect = Rect::new(10, 158, 830, 550);
    pub const EXT_FULL_HEADER: Rect = Rect::new(11, 159, 829, 181);
    pub const EXT_FULL_ROW_TOP: i32 = 183;
    pub const EXT_FULL_ROW_H: i32 = 26;

    pub const STATUS_BAR: Rect = Rect::new(1, 554, W - 1, H - 1);

    pub const fn tab_rect(tab: ViewTab) -> Rect {
        match tab {
            ViewTab::TreemapTree => TAB_TREEMAP,
            ViewTab::LargestFiles => TAB_LARGEST,
            ViewTab::Extensions => TAB_EXTENSIONS,
        }
    }

    pub const fn tree_row_rect(vis_idx: usize) -> Rect {
        let y = TREE_ROW_TOP + (vis_idx as i32) * TREE_ROW_H;
        Rect::new(TREE_PANEL.left + 2, y, TREE_PANEL.right - 8, y + TREE_ROW_H)
    }

    pub const fn tree_chevron_rect(vis_idx: usize, rel_depth: u8) -> Rect {
        let r = tree_row_rect(vis_idx);
        let indent = (rel_depth as i32) * 14;
        let x = r.left + 4 + indent;
        Rect::new(x, r.top + 2, x + 18, r.bottom - 2)
    }

    pub const fn ext_split_row_rect(vis_idx: usize) -> Rect {
        let y = EXT_ROW_TOP + (vis_idx as i32) * EXT_ROW_H;
        Rect::new(EXT_PANEL.left + 2, y, EXT_PANEL.right - 8, y + EXT_ROW_H)
    }

    pub const fn largest_row_rect(vis_idx: usize) -> Rect {
        let y = LARGEST_ROW_TOP + (vis_idx as i32) * LARGEST_ROW_H;
        Rect::new(
            LARGEST_PANEL.left + 2,
            y,
            LARGEST_PANEL.right - 8,
            y + LARGEST_ROW_H,
        )
    }

    pub const fn ext_full_row_rect(vis_idx: usize) -> Rect {
        let y = EXT_FULL_ROW_TOP + (vis_idx as i32) * EXT_FULL_ROW_H;
        Rect::new(
            EXT_FULL_PANEL.left + 2,
            y,
            EXT_FULL_PANEL.right - 8,
            y + EXT_FULL_ROW_H,
        )
    }
}

/// Flattened visible tree row under the active root directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeRow {
    pub node_id: usize,
    pub rel_depth: u8,
    pub is_dir: bool,
    pub is_expanded: bool,
    pub has_children: bool,
}

/// Interactive hit targets across the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    BtnRescan,
    BtnUp,
    BtnReset,
    BtnDrill,
    Tab(ViewTab),
    ChkLabels,
    ChkCushion,
    TreeToggle(usize), // index into `state.tree_rows`
    TreeRow(usize),    // index into `state.tree_rows`
    ExtRow(usize),     // index into `state.ext_stats`
    LargestRow(usize), // index into `state.largest_files`
    TreemapTile(usize), // `node_id` in `state.tree`
}

/// Side-effect requested by the pure state engine to be executed by the OS event loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppAction {
    None,
    Redraw,
    Rescan,
    ExportReport(ExportFormat),
}

pub struct AppState {
    pub tree: DiskTree,
    pub root_id: usize,
    pub selected_id: usize,
    pub hovered_tile_id: Option<usize>,
    pub hover: Option<Hit>,
    pub focused_node: Option<u32>,
    pub view: ViewTab,
    pub show_labels: bool,
    pub show_cushion: bool,
    pub sort_mode: SortMode,
    pub max_depth: u8,
    pub ext_filter: Option<String>,
    pub min_size_filter: u64,
    pub search_filter: String,
    pub expanded: Vec<bool>,
    pub tree_rows: Vec<TreeRow>,
    pub ext_stats: Vec<ExtStat>,
    pub largest_files: Vec<usize>,
    pub treemap: TreemapLayout,
    pub tree_scroll: usize,
    pub ext_scroll: usize,
    pub largest_scroll: usize,
    pub status_override: Option<String>,
    pub last_export: String,
    pub scan_count: u32,
    pub sem_log: SemanticLogger,
    pub clock_ms: u64,
}

impl AppState {
    pub fn new(tree: DiskTree) -> Self {
        let node_count = tree.nodes.len();
        let mut state = Self {
            tree,
            root_id: 0,
            selected_id: 0,
            hovered_tile_id: None,
            hover: None,
            focused_node: None,
            view: ViewTab::TreemapTree,
            show_labels: true,
            show_cushion: true,
            sort_mode: SortMode::SizeDesc,
            max_depth: MAX_TREEMAP_DEPTH,
            ext_filter: None,
            min_size_filter: 0,
            search_filter: String::new(),
            expanded: vec![false; node_count],
            tree_rows: Vec::new(),
            ext_stats: Vec::new(),
            largest_files: Vec::new(),
            treemap: TreemapLayout::default(),
            tree_scroll: 0,
            ext_scroll: 0,
            largest_scroll: 0,
            status_override: None,
            last_export: String::new(),
            scan_count: 1,
            sem_log: SemanticLogger::new("treemap"),
            clock_ms: 0,
        };
        state.init_default_expansion();
        state.rebuild_derived();
        // Pre-select the largest top-level entry for an immediately informative highlight.
        if let Some(&first_child) = state.tree.root().children.first() {
            state.selected_id = first_child;
        }
        state
    }

    #[inline]
    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn log_lifecycle(&mut self, ts_ms: u64, actor: LogActor, verb: &str, detail: &str) {
        self.clock_ms = ts_ms;
        self.sem_log.record(
            ts_ms,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            actor,
            false,
            true,
            verb,
            "treemap",
            detail,
        );
    }

    fn init_default_expansion(&mut self) {
        self.expanded.clear();
        self.expanded.resize(self.tree.nodes.len(), false);
        if self.root_id < self.expanded.len() {
            self.expanded[self.root_id] = true;
            // Expand the top 2 largest direct child directories so the tree looks rich right away.
            if let Some(root) = self.tree.get(self.root_id) {
                let mut opened = 0usize;
                for &cid in &root.children {
                    if let Some(c) = self.tree.get(cid) {
                        if c.is_dir && !c.children.is_empty() && opened < 2 {
                            if cid < self.expanded.len() {
                                self.expanded[cid] = true;
                                opened += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Replace the scanned tree after `Rescan /home`.
    pub fn apply_rescan(&mut self, new_tree: DiskTree) {
        self.tree = new_tree;
        self.root_id = 0;
        self.selected_id = self.tree.root().children.first().copied().unwrap_or(0);
        self.hovered_tile_id = None;
        self.ext_filter = None;
        self.tree_scroll = 0;
        self.ext_scroll = 0;
        self.largest_scroll = 0;
        self.scan_count = self.scan_count.saturating_add(1);
        self.init_default_expansion();
        self.rebuild_derived();
        let root = self.tree.root();
        self.status_override = Some(format!(
            "Rescanned {} ({}) — {} files, {}",
            root.path,
            self.tree.source.badge(),
            root.file_count,
            format_bytes(root.total_size)
        ));
    }

    pub fn rebuild_derived(&mut self) {
        self.rebuild_tree_rows();
        self.ext_stats = self.tree.compute_ext_stats(self.root_id);
        match self.sort_mode {
            SortMode::SizeDesc => {}
            SortMode::SizeAsc => self
                .ext_stats
                .sort_by(|a, b| a.total_size.cmp(&b.total_size).then_with(|| a.ext.cmp(&b.ext))),
            SortMode::NameAsc => self.ext_stats.sort_by(|a, b| a.ext.cmp(&b.ext)),
            SortMode::FilesDesc => self
                .ext_stats
                .sort_by(|a, b| b.file_count.cmp(&a.file_count).then_with(|| b.total_size.cmp(&a.total_size))),
        }

        let mut files = self.tree.compute_largest_files(self.root_id, MAX_LARGEST_FILES);
        let q = self.search_filter.trim().to_ascii_lowercase();
        let min_sz = self.min_size_filter;
        let ext_f = self.ext_filter.clone();
        if min_sz > 0 || !q.is_empty() || ext_f.is_some() {
            files.retain(|&nid| {
                let Some(n) = self.tree.get(nid) else {
                    return false;
                };
                if n.own_size < min_sz {
                    return false;
                }
                if let Some(ref ef) = ext_f {
                    if !n.ext.eq_ignore_ascii_case(ef) {
                        return false;
                    }
                }
                if !q.is_empty()
                    && !n.name.to_ascii_lowercase().contains(&q)
                    && !n.path.to_ascii_lowercase().contains(&q)
                {
                    return false;
                }
                true
            });
        }
        match self.sort_mode {
            SortMode::SizeDesc | SortMode::FilesDesc => {}
            SortMode::SizeAsc => files.sort_by(|&a, &b| {
                let na = &self.tree.nodes[a];
                let nb = &self.tree.nodes[b];
                na.own_size.cmp(&nb.own_size).then_with(|| na.name.cmp(&nb.name))
            }),
            SortMode::NameAsc => files.sort_by(|&a, &b| {
                let na = &self.tree.nodes[a];
                let nb = &self.tree.nodes[b];
                na.name.cmp(&nb.name).then_with(|| nb.own_size.cmp(&na.own_size))
            }),
        }
        self.largest_files = files;

        self.treemap = TreemapLayout::compute_with_depth(
            &self.tree,
            self.root_id,
            layout::TREEMAP_CANVAS,
            self.max_depth,
        );
        // Clear extension filter if that extension no longer exists under the new root.
        if let Some(ref f) = self.ext_filter {
            if !self.ext_stats.iter().any(|s| s.ext == *f) {
                self.ext_filter = None;
            }
        }
        self.clamp_scrolls();
    }

    pub fn rebuild_tree_rows(&mut self) {
        self.tree_rows.clear();
        if self.tree.get(self.root_id).is_none() {
            return;
        }
        // Iterative preorder traversal under `root_id` (displaying root's subtree).
        let mut stack: Vec<(usize, u8)> = vec![(self.root_id, 0)];
        while let Some((nid, rel_depth)) = stack.pop() {
            let Some(node) = self.tree.get(nid) else {
                continue;
            };
            let has_children = node.is_dir && !node.children.is_empty();
            let is_expanded = nid == self.root_id
                || (has_children && self.expanded.get(nid).copied().unwrap_or(false));

            self.tree_rows.push(TreeRow {
                node_id: nid,
                rel_depth,
                is_dir: node.is_dir,
                is_expanded,
                has_children,
            });

            if is_expanded && has_children {
                let mut children = node.children.clone();
                match self.sort_mode {
                    SortMode::SizeDesc => {}
                    SortMode::SizeAsc => children.sort_by(|&a, &b| {
                        let na = &self.tree.nodes[a];
                        let nb = &self.tree.nodes[b];
                        na.total_size.cmp(&nb.total_size).then_with(|| na.name.cmp(&nb.name))
                    }),
                    SortMode::NameAsc => children.sort_by(|&a, &b| {
                        let na = &self.tree.nodes[a];
                        let nb = &self.tree.nodes[b];
                        na.name.cmp(&nb.name)
                    }),
                    SortMode::FilesDesc => children.sort_by(|&a, &b| {
                        let na = &self.tree.nodes[a];
                        let nb = &self.tree.nodes[b];
                        nb.file_count.cmp(&na.file_count).then_with(|| nb.total_size.cmp(&na.total_size))
                    }),
                }
                for cid in children.into_iter().rev() {
                    stack.push((cid, rel_depth.saturating_add(1)));
                }
            }
        }
        self.clamp_scrolls();
    }

    pub fn clamp_scrolls(&mut self) {
        let max_tree = self.tree_rows.len().saturating_sub(VISIBLE_TREE_ROWS);
        if self.tree_scroll > max_tree {
            self.tree_scroll = max_tree;
        }
        let ext_vis = match self.view {
            ViewTab::Extensions => VISIBLE_EXT_ROWS_FULL,
            _ => VISIBLE_EXT_ROWS_SPLIT,
        };
        let max_ext = self.ext_stats.len().saturating_sub(ext_vis);
        if self.ext_scroll > max_ext {
            self.ext_scroll = max_ext;
        }
        let max_lg = self.largest_files.len().saturating_sub(VISIBLE_LARGEST_ROWS);
        if self.largest_scroll > max_lg {
            self.largest_scroll = max_lg;
        }
    }

    #[inline]
    pub fn can_go_up(&self) -> bool {
        self.root_id != 0 && self.tree.get(self.root_id).and_then(|n| n.parent).is_some()
    }

    #[inline]
    pub fn can_drill_down(&self) -> bool {
        self.drill_target_for(self.selected_id).is_some()
    }

    /// Resolve which directory `drill_down` would enter for `node_id` (if different from `root_id`).
    pub fn drill_target_for(&self, node_id: usize) -> Option<usize> {
        let node = self.tree.get(node_id)?;
        if node.is_dir {
            if node_id != self.root_id && !node.children.is_empty() {
                Some(node_id)
            } else {
                None
            }
        } else {
            let parent = node.parent?;
            if parent != self.root_id {
                Some(parent)
            } else {
                None
            }
        }
    }

    pub fn select_node(&mut self, node_id: usize, reveal_in_tree: bool) {
        if self.tree.get(node_id).is_none() {
            return;
        }
        self.selected_id = node_id;
        self.status_override = None;
        if reveal_in_tree && self.tree.is_descendant_of(node_id, self.root_id) {
            // Expand all ancestors between `node_id` and `root_id`.
            let mut cur = self.tree.get(node_id).and_then(|n| n.parent);
            let mut changed = false;
            let mut hops = 0usize;
            while let Some(pid) = cur {
                if pid < self.expanded.len() && !self.expanded[pid] {
                    self.expanded[pid] = true;
                    changed = true;
                }
                if pid == self.root_id || hops > 32 {
                    break;
                }
                hops += 1;
                cur = self.tree.get(pid).and_then(|n| n.parent);
            }
            if changed {
                self.rebuild_tree_rows();
            }
            if let Some(pos) = self.tree_rows.iter().position(|r| r.node_id == node_id) {
                if pos < self.tree_scroll {
                    self.tree_scroll = pos;
                } else if pos >= self.tree_scroll + VISIBLE_TREE_ROWS {
                    self.tree_scroll = pos + 1 - VISIBLE_TREE_ROWS;
                }
            }
        }
    }

    pub fn toggle_expand(&mut self, node_id: usize) -> bool {
        if node_id == self.root_id {
            return false;
        }
        let Some(node) = self.tree.get(node_id) else {
            return false;
        };
        if !node.is_dir || node.children.is_empty() || node_id >= self.expanded.len() {
            return false;
        }
        self.expanded[node_id] = !self.expanded[node_id];
        self.status_override = None;
        self.rebuild_tree_rows();
        true
    }

    pub fn drill_down(&mut self, node_id: usize) -> bool {
        let Some(target_dir) = self.drill_target_for(node_id) else {
            return false;
        };
        self.root_id = target_dir;
        if target_dir < self.expanded.len() {
            self.expanded[target_dir] = true;
        }
        self.selected_id = self
            .tree
            .get(target_dir)
            .and_then(|d| d.children.first().copied())
            .unwrap_or(target_dir);
        self.hovered_tile_id = None;
        self.tree_scroll = 0;
        self.ext_scroll = 0;
        self.largest_scroll = 0;
        self.status_override = None;
        self.rebuild_derived();
        true
    }

    pub fn up_folder(&mut self) -> bool {
        let Some(parent_id) = self.tree.get(self.root_id).and_then(|n| n.parent) else {
            return false;
        };
        let prev_root = self.root_id;
        self.root_id = parent_id;
        if parent_id < self.expanded.len() {
            self.expanded[parent_id] = true;
        }
        self.hovered_tile_id = None;
        self.tree_scroll = 0;
        self.ext_scroll = 0;
        self.largest_scroll = 0;
        self.status_override = None;
        self.rebuild_derived();
        self.select_node(prev_root, true);
        true
    }

    pub fn reset_root(&mut self) -> bool {
        if self.root_id == 0 {
            return false;
        }
        self.root_id = 0;
        self.hovered_tile_id = None;
        self.tree_scroll = 0;
        self.ext_scroll = 0;
        self.largest_scroll = 0;
        self.status_override = None;
        self.init_default_expansion();
        self.rebuild_derived();
        self.selected_id = self.tree.root().children.first().copied().unwrap_or(0);
        true
    }

    pub fn set_view(&mut self, tab: ViewTab) {
        if self.view != tab {
            self.view = tab;
            self.hovered_tile_id = None;
            self.clamp_scrolls();
        }
    }

    pub fn toggle_labels(&mut self) {
        self.show_labels = !self.show_labels;
        self.status_override = Some(format!(
            "Treemap labels {}",
            if self.show_labels { "enabled" } else { "hidden" }
        ));
    }

    pub fn toggle_cushion(&mut self) {
        self.show_cushion = !self.show_cushion;
        self.status_override = Some(format!(
            "3D cushion shading {}",
            if self.show_cushion { "enabled" } else { "disabled (flat mode)" }
        ));
    }

    pub fn toggle_ext_filter(&mut self, ext: &str) {
        let same = self.ext_filter.as_deref() == Some(ext);
        if same {
            self.ext_filter = None;
            self.status_override = Some(String::from("Cleared extension highlight filter"));
        } else {
            self.ext_filter = Some(String::from(ext));
            self.status_override = Some(format!("Highlighting extension {}", ext));
        }
        self.rebuild_derived();
    }

    pub fn set_sort_mode(&mut self, mode: SortMode) {
        self.sort_mode = mode;
        self.rebuild_derived();
        self.status_override = Some(format!("Sorted by {}", mode.as_str()));
    }

    pub fn set_min_size_filter(&mut self, bytes: u64) {
        self.min_size_filter = bytes;
        self.largest_scroll = 0;
        self.rebuild_derived();
        self.status_override = if bytes == 0 {
            Some(String::from("Cleared minimum size filter"))
        } else {
            Some(format!(
                "Min size >= {} ({} files)",
                format_bytes(bytes),
                self.largest_files.len()
            ))
        };
    }

    pub fn set_search_filter(&mut self, query: &str) {
        self.search_filter = String::from(query.trim());
        self.largest_scroll = 0;
        self.rebuild_derived();
        self.status_override = if self.search_filter.is_empty() {
            Some(String::from("Cleared search filter"))
        } else {
            Some(format!(
                "Search '{}' matched {} files",
                self.search_filter,
                self.largest_files.len()
            ))
        };
    }

    pub fn clear_filters(&mut self) {
        self.ext_filter = None;
        self.min_size_filter = 0;
        self.search_filter.clear();
        self.rebuild_derived();
        self.status_override = Some(String::from("Cleared all filters"));
    }

    pub fn set_max_depth(&mut self, depth: u8) {
        self.max_depth = depth.clamp(1, 6);
        self.treemap = TreemapLayout::compute_with_depth(
            &self.tree,
            self.root_id,
            layout::TREEMAP_CANVAS,
            self.max_depth,
        );
        self.status_override = Some(format!(
            "Treemap depth {} ({} tiles)",
            self.max_depth,
            self.treemap.tiles.len()
        ));
    }

    pub fn zoom_in(&mut self) -> bool {
        if self.drill_down(self.selected_id) {
            return true;
        }
        if self.max_depth < 6 {
            self.set_max_depth(self.max_depth + 1);
            return true;
        }
        false
    }

    pub fn zoom_out(&mut self) -> bool {
        if self.up_folder() {
            return true;
        }
        if self.max_depth > 1 {
            self.set_max_depth(self.max_depth - 1);
            return true;
        }
        false
    }

    pub fn find_node_by_query(&self, query: &str) -> Option<usize> {
        let q = query.trim();
        if q.is_empty() {
            return None;
        }
        if let Some(id) = self.tree.nodes.iter().position(|n| n.path == q) {
            return Some(id);
        }
        let low = q.to_ascii_lowercase();
        if let Some(id) = self
            .tree
            .nodes
            .iter()
            .position(|n| self.tree.is_descendant_of(self.node_index_of(n), self.root_id) && n.name.eq_ignore_ascii_case(q))
        {
            return Some(id);
        }
        self.tree
            .nodes
            .iter()
            .enumerate()
            .find(|(_, n)| {
                n.name.to_ascii_lowercase().contains(&low)
                    || n.path.to_ascii_lowercase().contains(&low)
            })
            .map(|(i, _)| i)
    }

    fn node_index_of(&self, node: &crate::scanner::FsNode) -> usize {
        self.tree
            .nodes
            .iter()
            .position(|n| n.path == node.path)
            .unwrap_or(0)
    }

    pub fn scroll_list_pane(&mut self, pane: &str, raw: &str) -> bool {
        let s = raw.trim();
        if s.is_empty() {
            return false;
        }
        let (scroll_ref, max_s, page) = match pane {
            "tree" => (
                &mut self.tree_scroll,
                self.tree_rows.len().saturating_sub(VISIBLE_TREE_ROWS),
                VISIBLE_TREE_ROWS,
            ),
            "ext" => {
                let vis = if self.view == ViewTab::Extensions {
                    VISIBLE_EXT_ROWS_FULL
                } else {
                    VISIBLE_EXT_ROWS_SPLIT
                };
                (&mut self.ext_scroll, self.ext_stats.len().saturating_sub(vis), vis)
            }
            "largest" => (
                &mut self.largest_scroll,
                self.largest_files.len().saturating_sub(VISIBLE_LARGEST_ROWS),
                VISIBLE_LARGEST_ROWS,
            ),
            _ => return false,
        };
        let next = if verb_eq(s, "up") {
            scroll_ref.saturating_sub(1)
        } else if verb_eq(s, "down") {
            (*scroll_ref + 1).min(max_s)
        } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
            scroll_ref.saturating_sub(page)
        } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
            (*scroll_ref + page).min(max_s)
        } else if verb_eq(s, "top") || verb_eq(s, "home") {
            0
        } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
            max_s
        } else if let Some(v) = parse_adjust_delta(s, *scroll_ref as i32, 1, 0, max_s as i32) {
            v.max(0) as usize
        } else {
            return false;
        };
        *scroll_ref = next;
        true
    }

    /// Generate a disk usage summary report (`csv`, `json`, or `txt`) for the active root.
    pub fn export_report(&self, fmt: ExportFormat) -> String {
        let root = self.tree.get(self.root_id).unwrap_or_else(|| self.tree.root());
        match fmt {
            ExportFormat::Csv => {
                let mut out = String::from("kind,name,path,bytes,share\n");
                out.push_str(&format!(
                    "root,{},{},{},100.0%\n",
                    root.name, root.path, root.total_size
                ));
                for &nid in self.largest_files.iter().take(20) {
                    if let Some(n) = self.tree.get(nid) {
                        out.push_str(&format!(
                            "file,{},{},{},{}\n",
                            n.name,
                            n.path,
                            n.own_size,
                            format_pct(n.own_size, root.total_size)
                        ));
                    }
                }
                out
            }
            ExportFormat::Json => {
                let mut out = format!(
                    "{{\"root\":\"{}\",\"bytes\":{},\"files\":{},\"dirs\":{},\"sort\":\"{}\",\"depth\":{},\"extensions\":[",
                    root.path,
                    root.total_size,
                    root.file_count,
                    root.dir_count,
                    self.sort_mode.as_str(),
                    self.max_depth
                );
                for (i, e) in self.ext_stats.iter().take(12).enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&format!(
                        "{{\"ext\":\"{}\",\"files\":{},\"bytes\":{},\"share\":\"{}\"}}",
                        e.ext,
                        e.file_count,
                        e.total_size,
                        format_permille(e.permille, e.total_size > 0)
                    ));
                }
                out.push_str("],\"largest\":[");
                for (i, &nid) in self.largest_files.iter().take(12).enumerate() {
                    if let Some(n) = self.tree.get(nid) {
                        if i > 0 {
                            out.push(',');
                        }
                        out.push_str(&format!(
                            "{{\"name\":\"{}\",\"path\":\"{}\",\"bytes\":{}}}",
                            n.name, n.path, n.own_size
                        ));
                    }
                }
                out.push_str("]}\n");
                out
            }
            ExportFormat::Text => {
                let mut out = format!(
                    "TreeMap Disk Report: {}\nTotal: {} ({} files, {} folders)\nSort: {} | Depth: {}\n",
                    root.path,
                    format_bytes(root.total_size),
                    root.file_count,
                    root.dir_count,
                    self.sort_mode.as_str(),
                    self.max_depth
                );
                for (i, &nid) in self.largest_files.iter().take(15).enumerate() {
                    if let Some(n) = self.tree.get(nid) {
                        out.push_str(&format!(
                            "  #{:02} {:>10}  {}\n",
                            i + 1,
                            format_bytes(n.own_size),
                            n.path
                        ));
                    }
                }
                out
            }
        }
    }

    pub fn move_selection(&mut self, delta: i32) -> bool {
        match self.view {
            ViewTab::TreemapTree => {
                if self.tree_rows.is_empty() {
                    return false;
                }
                let cur = self
                    .tree_rows
                    .iter()
                    .position(|r| r.node_id == self.selected_id)
                    .unwrap_or(0);
                let next = (cur as i32 + delta).clamp(0, (self.tree_rows.len() - 1) as i32) as usize;
                let nid = self.tree_rows[next].node_id;
                self.select_node(nid, true);
                true
            }
            ViewTab::LargestFiles => {
                if self.largest_files.is_empty() {
                    return false;
                }
                let cur = self
                    .largest_files
                    .iter()
                    .position(|&id| id == self.selected_id)
                    .unwrap_or(0);
                let next =
                    (cur as i32 + delta).clamp(0, (self.largest_files.len() - 1) as i32) as usize;
                self.selected_id = self.largest_files[next];
                self.status_override = None;
                if next < self.largest_scroll {
                    self.largest_scroll = next;
                } else if next >= self.largest_scroll + VISIBLE_LARGEST_ROWS {
                    self.largest_scroll = next + 1 - VISIBLE_LARGEST_ROWS;
                }
                true
            }
            ViewTab::Extensions => {
                if self.ext_stats.is_empty() {
                    return false;
                }
                let cur = self
                    .ext_filter
                    .as_deref()
                    .and_then(|e| self.ext_stats.iter().position(|s| s.ext == e))
                    .unwrap_or(0);
                let next =
                    (cur as i32 + delta).clamp(0, (self.ext_stats.len() - 1) as i32) as usize;
                self.ext_filter = Some(self.ext_stats[next].ext.clone());
                self.status_override = None;
                if next < self.ext_scroll {
                    self.ext_scroll = next;
                } else if next >= self.ext_scroll + VISIBLE_EXT_ROWS_FULL {
                    self.ext_scroll = next + 1 - VISIBLE_EXT_ROWS_FULL;
                }
                true
            }
        }
    }

    pub fn scroll_at(&mut self, x: i32, y: i32, delta_rows: i32) -> bool {
        if delta_rows == 0 {
            return false;
        }
        match self.view {
            ViewTab::TreemapTree => {
                if layout::TREE_PANEL.contains_point(x, y) {
                    let max_s = self.tree_rows.len().saturating_sub(VISIBLE_TREE_ROWS);
                    let next = (self.tree_scroll as i32 + delta_rows).clamp(0, max_s as i32) as usize;
                    if next != self.tree_scroll {
                        self.tree_scroll = next;
                        return true;
                    }
                } else if layout::EXT_PANEL.contains_point(x, y) {
                    let max_s = self.ext_stats.len().saturating_sub(VISIBLE_EXT_ROWS_SPLIT);
                    let next = (self.ext_scroll as i32 + delta_rows).clamp(0, max_s as i32) as usize;
                    if next != self.ext_scroll {
                        self.ext_scroll = next;
                        return true;
                    }
                }
                false
            }
            ViewTab::LargestFiles => {
                let max_s = self.largest_files.len().saturating_sub(VISIBLE_LARGEST_ROWS);
                let next = (self.largest_scroll as i32 + delta_rows).clamp(0, max_s as i32) as usize;
                if next != self.largest_scroll {
                    self.largest_scroll = next;
                    return true;
                }
                false
            }
            ViewTab::Extensions => {
                let max_s = self.ext_stats.len().saturating_sub(VISIBLE_EXT_ROWS_FULL);
                let next = (self.ext_scroll as i32 + delta_rows).clamp(0, max_s as i32) as usize;
                if next != self.ext_scroll {
                    self.ext_scroll = next;
                    return true;
                }
                false
            }
        }
    }

    pub fn apply_click(&mut self, hit: Hit, is_double_click: bool) -> AppAction {
        match hit {
            Hit::BtnRescan => AppAction::Rescan,
            Hit::BtnUp => {
                if self.up_folder() {
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::BtnReset => {
                if self.reset_root() {
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::BtnDrill => {
                if self.drill_down(self.selected_id) {
                    self.set_view(ViewTab::TreemapTree);
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::Tab(tab) => {
                self.set_view(tab);
                AppAction::Redraw
            }
            Hit::ChkLabels => {
                self.toggle_labels();
                AppAction::Redraw
            }
            Hit::ChkCushion => {
                self.toggle_cushion();
                AppAction::Redraw
            }
            Hit::TreeToggle(row_idx) => {
                if let Some(row) = self.tree_rows.get(row_idx).copied() {
                    self.select_node(row.node_id, false);
                    let _ = self.toggle_expand(row.node_id);
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::TreeRow(row_idx) => {
                if let Some(row) = self.tree_rows.get(row_idx).copied() {
                    if is_double_click && row.is_dir && row.node_id != self.root_id {
                        let _ = self.drill_down(row.node_id);
                    } else {
                        self.select_node(row.node_id, false);
                    }
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::ExtRow(ext_idx) => {
                if let Some(stat) = self.ext_stats.get(ext_idx) {
                    let ext = stat.ext.clone();
                    if is_double_click && self.view == ViewTab::Extensions {
                        self.ext_filter = Some(ext);
                        self.set_view(ViewTab::TreemapTree);
                    } else {
                        self.toggle_ext_filter(&ext);
                    }
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::LargestRow(lg_idx) => {
                if let Some(&nid) = self.largest_files.get(lg_idx) {
                    if is_double_click {
                        if let Some(parent) = self.tree.get(nid).and_then(|n| n.parent) {
                            if parent != self.root_id {
                                let _ = self.drill_down(parent);
                            }
                        }
                        self.set_view(ViewTab::TreemapTree);
                        self.select_node(nid, true);
                    } else {
                        self.select_node(nid, false);
                    }
                    AppAction::Redraw
                } else {
                    AppAction::None
                }
            }
            Hit::TreemapTile(nid) => {
                if is_double_click {
                    if !self.drill_down(nid) {
                        self.select_node(nid, true);
                    }
                } else {
                    self.select_node(nid, true);
                }
                AppAction::Redraw
            }
        }
    }

    /// Hit-test local window coordinates `(x, y)` against all interactive elements.
    pub fn hit_test(&self, x: i32, y: i32) -> Option<Hit> {
        if layout::BTN_RESCAN.contains_point(x, y) {
            return Some(Hit::BtnRescan);
        }
        if layout::BTN_UP.contains_point(x, y) {
            return Some(Hit::BtnUp);
        }
        if layout::BTN_RESET.contains_point(x, y) {
            return Some(Hit::BtnReset);
        }
        if layout::BTN_DRILL.contains_point(x, y) {
            return Some(Hit::BtnDrill);
        }
        for tab in ViewTab::ALL {
            if layout::tab_rect(tab).contains_point(x, y) {
                return Some(Hit::Tab(tab));
            }
        }
        if layout::CHK_LABELS.contains_point(x, y) {
            return Some(Hit::ChkLabels);
        }
        if layout::CHK_CUSHION.contains_point(x, y) {
            return Some(Hit::ChkCushion);
        }

        match self.view {
            ViewTab::TreemapTree => {
                if layout::TREE_PANEL.contains_point(x, y) {
                    for vis in 0..VISIBLE_TREE_ROWS {
                        let idx = self.tree_scroll + vis;
                        let Some(row) = self.tree_rows.get(idx) else {
                            break;
                        };
                        let r = layout::tree_row_rect(vis);
                        if r.contains_point(x, y) {
                            if row.has_children && row.node_id != self.root_id {
                                let chev = layout::tree_chevron_rect(vis, row.rel_depth);
                                if chev.contains_point(x, y) {
                                    return Some(Hit::TreeToggle(idx));
                                }
                            }
                            return Some(Hit::TreeRow(idx));
                        }
                    }
                }
                if layout::EXT_PANEL.contains_point(x, y) {
                    for vis in 0..VISIBLE_EXT_ROWS_SPLIT {
                        let idx = self.ext_scroll + vis;
                        if idx >= self.ext_stats.len() {
                            break;
                        }
                        if layout::ext_split_row_rect(vis).contains_point(x, y) {
                            return Some(Hit::ExtRow(idx));
                        }
                    }
                }
                if layout::TREEMAP_CANVAS.contains_point(x, y) {
                    if let Some(nid) = self.treemap.hit_test(x, y) {
                        return Some(Hit::TreemapTile(nid));
                    }
                }
            }
            ViewTab::LargestFiles => {
                if layout::LARGEST_PANEL.contains_point(x, y) {
                    for vis in 0..VISIBLE_LARGEST_ROWS {
                        let idx = self.largest_scroll + vis;
                        if idx >= self.largest_files.len() {
                            break;
                        }
                        if layout::largest_row_rect(vis).contains_point(x, y) {
                            return Some(Hit::LargestRow(idx));
                        }
                    }
                }
            }
            ViewTab::Extensions => {
                if layout::EXT_FULL_PANEL.contains_point(x, y) {
                    for vis in 0..VISIBLE_EXT_ROWS_FULL {
                        let idx = self.ext_scroll + vis;
                        if idx >= self.ext_stats.len() {
                            break;
                        }
                        if layout::ext_full_row_rect(vis).contains_point(x, y) {
                            return Some(Hit::ExtRow(idx));
                        }
                    }
                }
            }
        }
        None
    }

    /// Descriptive primary status bar text showing hovered tile or selected node path + size.
    pub fn status_primary(&self) -> String {
        let root_total = self.tree.get(self.root_id).map(|r| r.total_size).unwrap_or(0);
        if let Some(hid) = self.hovered_tile_id {
            if let Some(node) = self.tree.get(hid) {
                return format!(
                    "Hover: {}  •  {} ({})",
                    node.path,
                    format_bytes(node.total_size),
                    format_pct(node.total_size, root_total)
                );
            }
        }
        if let Some(ref msg) = self.status_override {
            return msg.clone();
        }
        if let Some(node) = self.tree.get(self.selected_id) {
            if node.is_dir {
                format!(
                    "Selected: {}  •  {} ({})  •  {} files",
                    node.path,
                    format_bytes(node.total_size),
                    format_pct(node.total_size, root_total),
                    node.file_count
                )
            } else {
                format!(
                    "Selected: {}  •  {} ({})  [{}]",
                    node.path,
                    format_bytes(node.own_size),
                    format_pct(node.own_size, root_total),
                    node.ext
                )
            }
        } else {
            String::from("Ready")
        }
    }

    /// Breadcrumb summary line for the active root directory.
    pub fn root_summary(&self) -> String {
        let Some(root) = self.tree.get(self.root_id) else {
            return String::from("/home");
        };
        format!(
            "{}   •   {}   ({} files, {} folders)",
            root.path,
            format_bytes(root.total_size),
            root.file_count,
            root.dir_count
        )
    }

    /// Right-side badge text in status bar.
    pub fn status_badge(&self) -> String {
        if let Some(ref ext) = self.ext_filter {
            format!("Filter: {}  •  {}", ext, self.tree.source.badge())
        } else if self.tree.real_files > 0 && self.tree.source == crate::scanner::ScanSource::LivePlusSample {
            format!(
                "{} ({} live)",
                self.tree.source.badge(),
                self.tree.real_files
            )
        } else {
            String::from(self.tree.source.badge())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gui_core::Rect;
    use crate::layout_tm::{
        apply_cushion_shade, cushion_shade_factor, mean_aspect_x1000, norm_coord_128,
        squarify_items,
    };
    use crate::scanner::{
        build_sample_tree, ext_color, extract_ext, format_bytes, format_pct, RawEntry, ScanSource,
    };

    #[test]
    fn sample_tree_totals_and_sorting_are_exact() {
        let tree = build_sample_tree();
        let root = tree.root();
        assert_eq!(root.path, "/home");
        assert!(root.file_count >= 50);
        assert!(root.total_size > 10 * 1024 * 1024);

        // Sum of direct children equals root total_size and children are descending.
        let mut sum = 0u64;
        let mut prev = u64::MAX;
        for &cid in &root.children {
            let c = tree.get(cid).unwrap();
            assert!(c.total_size <= prev, "children must be sorted descending");
            prev = c.total_size;
            sum += c.total_size;
        }
        assert_eq!(sum, root.total_size);
    }

    #[test]
    fn merge_sample_preserves_real_entries_when_home_is_tiny() {
        let entries = [
            RawEntry {
                path: String::from("/home/my_notes.txt"),
                is_dir: false,
                size: 4096,
                is_real: true,
            },
            RawEntry {
                path: String::from("/home/custom_dir/app.elf"),
                is_dir: false,
                size: 8192,
                is_real: true,
            },
        ];
        let mut tree = DiskTree::from_entries(&entries, ScanSource::LiveHome);
        assert_eq!(tree.real_files, 2);
        assert_eq!(tree.real_bytes, 12288);

        tree.merge_sample_if_tiny();
        assert_eq!(tree.source, ScanSource::LivePlusSample);
        assert_eq!(tree.real_files, 2);
        assert_eq!(tree.real_bytes, 12288);
        assert!(tree.root().file_count > 50);
        assert!(tree.find_child_by_name(0, "my_notes.txt").is_some());
        assert!(tree.find_child_by_name(0, "custom_dir").is_some());
        assert!(tree.find_child_by_name(0, "apps").is_some());
    }

    #[test]
    fn live_home_above_threshold_stays_pure_live() {
        let mut entries = Vec::new();
        for i in 0..16 {
            entries.push(RawEntry {
                path: format!("/home/work/file_{}.elf", i),
                is_dir: false,
                size: 16 * 1024,
                is_real: true,
            });
        }
        let mut tree = DiskTree::from_entries(&entries, ScanSource::LiveHome);
        tree.merge_sample_if_tiny();
        assert_eq!(tree.source, ScanSource::LiveHome);
        assert_eq!(tree.root().file_count, 16);
        assert_eq!(tree.root().total_size, 16 * 16 * 1024);
    }

    #[test]
    fn extension_extraction_and_stats_breakdown() {
        assert_eq!(extract_ext("treemap.ELF"), ".elf");
        assert_eq!(extract_ext("archive.tar.gz"), ".gz");
        assert_eq!(extract_ext(".bashrc"), "(no ext)");
        assert_eq!(extract_ext("README"), "(no ext)");
        assert_ne!(ext_color(".elf"), ext_color(".fmp"));
        assert_ne!(ext_color(".png"), ext_color(".json"));

        let tree = build_sample_tree();
        let exts = tree.compute_ext_stats(0);
        assert!(exts.len() >= 10);
        let sum_bytes: u64 = exts.iter().map(|e| e.total_size).sum();
        let sum_files: u32 = exts.iter().map(|e| e.file_count).sum();
        assert_eq!(sum_bytes, tree.root().total_size);
        assert_eq!(sum_files, tree.root().file_count);
        for w in exts.windows(2) {
            assert!(w[0].total_size >= w[1].total_size);
        }
    }

    #[test]
    fn largest_files_are_strictly_non_increasing() {
        let tree = build_sample_tree();
        let top = tree.compute_largest_files(0, 20);
        assert_eq!(top.len(), 20);
        for w in top.windows(2) {
            assert!(tree.get(w[0]).unwrap().own_size >= tree.get(w[1]).unwrap().own_size);
        }
        // Top file in sample is browser_core.fmp (4_820_992 bytes).
        assert_eq!(tree.get(top[0]).unwrap().name, "browser_core.fmp");
    }

    #[test]
    fn squarified_treemap_covers_bounds_without_overlap_and_low_aspect() {
        let bounds = Rect::from_xywh(12, 318, 816, 230);
        let items = vec![(1, 600), (2, 600), (3, 400), (4, 300), (5, 200), (6, 200), (7, 100)];
        let rects = squarify_items(&items, bounds);
        assert_eq!(rects.len(), items.len());

        let mut area_sum: i64 = 0;
        for (i, &(_, r1)) in rects.iter().enumerate() {
            assert!(r1.width() > 0 && r1.height() > 0);
            assert!(r1.left >= bounds.left && r1.right <= bounds.right);
            assert!(r1.top >= bounds.top && r1.bottom <= bounds.bottom);
            area_sum += (r1.width() as i64) * (r1.height() as i64);
            for &(_, r2) in rects.iter().skip(i + 1) {
                assert!(r1.intersect(r2).is_empty(), "tiles must not overlap: {:?} vs {:?}", r1, r2);
            }
        }
        assert_eq!(area_sum, (bounds.width() as i64) * (bounds.height() as i64));

        // Check full hierarchical treemap layout on sample tree.
        let tree = build_sample_tree();
        let tm = TreemapLayout::compute(&tree, 0, bounds);
        assert!(tm.tiles.len() >= 40);
        assert!(!tm.frames.is_empty());
        let avg_aspect = mean_aspect_x1000(&tm.tiles);
        assert!(
            avg_aspect < 3500,
            "squarified treemap should have compact aspect ratios, got {}",
            avg_aspect
        );
        // Every tile fits inside canvas bounds.
        for t in &tm.tiles {
            assert!(t.rect.left >= bounds.left && t.rect.right <= bounds.right);
            assert!(t.rect.top >= bounds.top && t.rect.bottom <= bounds.bottom);
        }
    }

    #[test]
    fn cushion_shading_lights_top_left_and_shadows_bottom_right() {
        let u_tl = norm_coord_128(10, 0, 100);
        let v_tl = norm_coord_128(10, 0, 100);
        let u_br = norm_coord_128(90, 0, 100);
        let v_br = norm_coord_128(90, 0, 100);

        let f_tl = cushion_shade_factor(u_tl, v_tl, u_tl, v_tl);
        let f_br = cushion_shade_factor(u_br, v_br, u_br, v_br);
        assert!(
            f_tl > f_br + 120,
            "top-left cushion ({}) should be significantly brighter than bottom-right ({})",
            f_tl,
            f_br
        );

        let base = gui_core::Color::rgb(20, 184, 166);
        let lit = apply_cushion_shade(base, f_tl, false);
        let dark = apply_cushion_shade(base, f_br, false);
        assert!(lit.g > dark.g && lit.b > dark.b);
        let dim = apply_cushion_shade(base, f_tl, true);
        assert!(dim.g < lit.g);
    }

    #[test]
    fn formatting_and_edge_cases_never_panic() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KiB");
        assert_eq!(format_bytes(2 * 1024 * 1024), "2.0 MiB");
        assert_eq!(format_bytes(3 * 1024 * 1024 * 1024), "3.00 GiB");
        assert_eq!(format_pct(0, 0), "0.0%");
        assert_eq!(format_pct(1, 100_000), "<0.1%");
        assert_eq!(format_pct(1, 4), "25.0%");

        // Empty tree and out-of-bounds clicks never panic.
        let empty = DiskTree::empty("/home", ScanSource::Sample);
        let mut st = AppState::new(empty);
        assert_eq!(st.treemap.tiles.len(), 0);
        assert_eq!(st.hit_test(-50, -50), None);
        assert_eq!(st.hit_test(9999, 9999), None);
        assert!(!st.up_folder());
        assert!(!st.reset_root());
        assert!(!st.drill_down(999));
    }

    #[test]
    fn drill_down_up_folder_and_reset_root_navigation() {
        let mut st = AppState::new(build_sample_tree());
        assert_eq!(st.root_id, 0);
        assert!(!st.can_go_up());

        let apps_id = st.tree.find_child_by_name(0, "apps").unwrap();
        let pkg_id = st.tree.find_child_by_name(apps_id, "packages").unwrap();

        assert!(st.drill_down(apps_id));
        assert_eq!(st.root_id, apps_id);
        assert!(st.can_go_up());
        assert_eq!(st.treemap.root_id, apps_id);

        assert!(st.drill_down(pkg_id));
        assert_eq!(st.root_id, pkg_id);

        assert!(st.up_folder());
        assert_eq!(st.root_id, apps_id);
        assert_eq!(st.selected_id, pkg_id);

        assert!(st.reset_root());
        assert_eq!(st.root_id, 0);
        assert!(!st.can_go_up());
    }

    #[test]
    fn treemap_tile_click_selects_and_reveals_nested_file_in_tree() {
        let mut st = AppState::new(build_sample_tree());
        // Pick a deeply nested tile from the treemap and click its center.
        let tile = st
            .treemap
            .tiles
            .iter()
            .find(|t| st.tree.get(t.node_id).map(|n| n.depth >= 3).unwrap_or(false))
            .copied()
            .expect("expected nested tile in sample treemap");
        let cx = (tile.rect.left + tile.rect.right) / 2;
        let cy = (tile.rect.top + tile.rect.bottom) / 2;
        let hit = st.hit_test(cx, cy);
        assert_eq!(hit, Some(Hit::TreemapTile(tile.node_id)));

        let act = st.apply_click(hit.unwrap(), false);
        assert_eq!(act, AppAction::Redraw);
        assert_eq!(st.selected_id, tile.node_id);
        assert!(
            st.tree_rows.iter().any(|r| r.node_id == tile.node_id),
            "clicking a nested treemap tile must expand ancestors and reveal it in tree"
        );
    }

    #[test]
    fn extension_filter_and_checkbox_toggles() {
        let mut st = AppState::new(build_sample_tree());
        assert!(st.show_labels);
        assert!(st.show_cushion);
        assert!(st.ext_filter.is_none());

        assert_eq!(st.apply_click(Hit::ChkLabels, false), AppAction::Redraw);
        assert!(!st.show_labels);
        assert_eq!(st.apply_click(Hit::ChkCushion, false), AppAction::Redraw);
        assert!(!st.show_cushion);

        let top_ext = st.ext_stats[0].ext.clone();
        assert_eq!(st.apply_click(Hit::ExtRow(0), false), AppAction::Redraw);
        assert_eq!(st.ext_filter.as_deref(), Some(top_ext.as_str()));
        // Clicking the same extension row again clears the filter.
        assert_eq!(st.apply_click(Hit::ExtRow(0), false), AppAction::Redraw);
        assert!(st.ext_filter.is_none());
    }

    #[test]
    fn tree_expand_collapse_scroll_and_double_click_drill() {
        let mut st = AppState::new(build_sample_tree());
        let initial_rows = st.tree_rows.len();
        assert!(initial_rows > VISIBLE_TREE_ROWS);

        // Collapse row 1 (an expanded top-level directory)
        let dir_id = st.tree_rows[1].node_id;
        assert!(st.tree_rows[1].is_expanded);
        assert_eq!(st.apply_click(Hit::TreeToggle(1), false), AppAction::Redraw);
        assert!(st.tree_rows.len() < initial_rows);

        // Expand it back
        assert_eq!(st.apply_click(Hit::TreeToggle(1), false), AppAction::Redraw);
        assert_eq!(st.tree_rows.len(), initial_rows);

        // Mouse wheel scroll inside tree panel advances tree_scroll
        let tc_x = (layout::TREE_PANEL.left + layout::TREE_PANEL.right) / 2;
        let tc_y = (layout::TREE_PANEL.top + layout::TREE_PANEL.bottom) / 2;
        assert!(st.scroll_at(tc_x, tc_y, 2));
        assert_eq!(st.tree_scroll, 2);
        assert!(st.scroll_at(tc_x, tc_y, -2));
        assert_eq!(st.tree_scroll, 0);

        // Double-click directory row drills into it
        assert_eq!(st.apply_click(Hit::TreeRow(1), true), AppAction::Redraw);
        assert_eq!(st.root_id, dir_id);
    }

    #[test]
    fn zero_byte_files_and_empty_dirs_handled_safely() {
        let entries = [
            RawEntry {
                path: String::from("/home/empty_dir"),
                is_dir: true,
                size: 0,
                is_real: true,
            },
            RawEntry {
                path: String::from("/home/zero.log"),
                is_dir: false,
                size: 0,
                is_real: true,
            },
            RawEntry {
                path: String::from("/home/real.bin"),
                is_dir: false,
                size: 1024,
                is_real: true,
            },
        ];
        let tree = DiskTree::from_entries(&entries, ScanSource::LiveHome);
        let st = AppState::new(tree);
        assert_eq!(st.tree.root().total_size, 1024);
        assert_eq!(st.treemap.tiles.len(), 1);
        assert_eq!(st.ext_stats.len(), 2);
    }
}
