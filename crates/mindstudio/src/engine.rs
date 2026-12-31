//! Application state, `900x600` UI layout geometry, 24-level Undo/Redo,
//! pan/zoom, search & jump, hit-testing, and `FsBackend` persistence for MindStudio Pro.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::FsBackend;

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

use crate::io_formats::{
    export_mermaid, export_opml, export_pdf, export_png, export_svg, import_opml, parse_mind_json,
    serialize_mind_json,
};
use crate::layout::{
    compute_layout, fit_viewport, screen_fold_badge_rect, screen_node_rect, MapLayout,
};
use crate::model::{
    LayoutMode, MindMap, OutlineRow, Priority, ThemeId, MAX_LABEL_LEN, MAX_NOTE_LEN,
};

pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;
pub const WIN_W: u32 = 900;
pub const WIN_H: u32 = 600;

pub const MAX_UNDO: usize = 24;
pub const MAX_VIS_OUTLINE: usize = 15;
pub const OUTLINE_ROW_H: i32 = 26;

pub const DEFAULT_PROJECT_PATH: &str = "/home/.appdata/mindstudio/roadmap.mind.json";
pub const DEFAULT_EXPORT_DIR: &str = "/home/.appdata/mindstudio";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ribbon1Btn {
    Save,
    Load,
    ImportOpml,
    ExportOpml,
    ExportMermaid,
    ExportSvg,
    ExportPng,
    ExportPdf,
    Undo,
    Redo,
    CycleTheme,
}

impl Ribbon1Btn {
    pub const ALL: [Ribbon1Btn; 11] = [
        Self::Save,
        Self::Load,
        Self::ImportOpml,
        Self::ExportOpml,
        Self::ExportMermaid,
        Self::ExportSvg,
        Self::ExportPng,
        Self::ExportPdf,
        Self::Undo,
        Self::Redo,
        Self::CycleTheme,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ribbon2Btn {
    LayoutRadial,
    LayoutLogic,
    LayoutOrg,
    LayoutFishbone,
    AddChild,
    AddSibling,
    Fold,
    Delete,
    MoveUp,
    MoveDown,
    ZoomOut,
    Fit,
    ZoomIn,
    SearchNext,
    SearchClear,
}

impl Ribbon2Btn {
    pub const ALL: [Ribbon2Btn; 15] = [
        Self::LayoutRadial,
        Self::LayoutLogic,
        Self::LayoutOrg,
        Self::LayoutFishbone,
        Self::AddChild,
        Self::AddSibling,
        Self::Fold,
        Self::Delete,
        Self::MoveUp,
        Self::MoveDown,
        Self::ZoomOut,
        Self::Fit,
        Self::ZoomIn,
        Self::SearchNext,
        Self::SearchClear,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressBtn {
    Dec25,
    Inc25,
    ToggleDone,
    Reset0,
}

impl ProgressBtn {
    pub const ALL: [ProgressBtn; 4] = [Self::Dec25, Self::Inc25, Self::ToggleDone, Self::Reset0];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusTarget {
    Canvas,
    PathInput,
    SearchInput,
    LabelInput,
    NoteInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Ribbon1(Ribbon1Btn),
    PathInput,
    Ribbon2(Ribbon2Btn),
    SearchInput,
    ExpandAll,
    CollapseAll,
    OutlineRow(usize),
    OutlineFold(usize),
    CanvasNode(u32),
    CanvasFold(u32),
    CanvasEmpty,
    LabelInput,
    NoteInput,
    PriorityBtn(Priority),
    ProgressBtn(ProgressBtn),
    BranchColor(u8),
    ThemeBtn(ThemeId),
    InspectorFoldCheck,
}

/// Deterministic `900 x 600` window geometry shared by renderer, hit-tester, and Semantic UI.
pub struct UiLayout;

impl UiLayout {
    pub const fn ribbon1_bar() -> Rect {
        Rect::from_xywh(0, 32, 900, 32)
    }

    pub const fn ribbon2_bar() -> Rect {
        Rect::from_xywh(0, 64, 900, 32)
    }

    pub const fn outline_panel() -> Rect {
        Rect::from_xywh(6, 100, 178, 470)
    }

    pub const fn outline_header() -> Rect {
        Rect::from_xywh(6, 100, 178, 24)
    }

    pub const fn outline_expand_btn() -> Rect {
        Rect::from_xywh(140, 103, 18, 18)
    }

    pub const fn outline_collapse_btn() -> Rect {
        Rect::from_xywh(161, 103, 18, 18)
    }

    pub const fn outline_row_rect(vis_idx: usize) -> Rect {
        Rect::from_xywh(10, 128 + (vis_idx as i32) * OUTLINE_ROW_H, 170, OUTLINE_ROW_H - 2)
    }

    pub const fn outline_fold_rect(vis_idx: usize) -> Rect {
        Rect::from_xywh(12, 131 + (vis_idx as i32) * OUTLINE_ROW_H, 16, 18)
    }

    pub const fn canvas_rect() -> Rect {
        Rect::from_xywh(188, 100, 490, 470)
    }

    pub const fn inspector_panel() -> Rect {
        Rect::from_xywh(682, 100, 212, 470)
    }

    pub const fn inspector_header() -> Rect {
        Rect::from_xywh(682, 100, 212, 24)
    }

    pub const fn status_bar() -> Rect {
        Rect::from_xywh(0, 574, 900, 26)
    }

    pub const fn ribbon1_rect(btn: Ribbon1Btn) -> Rect {
        let y = 36;
        let h = 24;
        match btn {
            Ribbon1Btn::Save => Rect::from_xywh(8, y, 44, h),
            Ribbon1Btn::Load => Rect::from_xywh(55, y, 44, h),
            Ribbon1Btn::ImportOpml => Rect::from_xywh(102, y, 68, h),
            Ribbon1Btn::ExportOpml => Rect::from_xywh(173, y, 48, h),
            Ribbon1Btn::ExportMermaid => Rect::from_xywh(224, y, 44, h),
            Ribbon1Btn::ExportSvg => Rect::from_xywh(271, y, 40, h),
            Ribbon1Btn::ExportPng => Rect::from_xywh(314, y, 40, h),
            Ribbon1Btn::ExportPdf => Rect::from_xywh(357, y, 40, h),
            Ribbon1Btn::Undo => Rect::from_xywh(405, y, 44, h),
            Ribbon1Btn::Redo => Rect::from_xywh(452, y, 44, h),
            Ribbon1Btn::CycleTheme => Rect::from_xywh(742, y, 150, h),
        }
    }

    pub const fn path_input_rect() -> Rect {
        Rect::from_xywh(504, 36, 232, 24)
    }

    pub const fn ribbon2_rect(btn: Ribbon2Btn) -> Rect {
        let y = 68;
        let h = 24;
        match btn {
            Ribbon2Btn::LayoutRadial => Rect::from_xywh(8, y, 60, h),
            Ribbon2Btn::LayoutLogic => Rect::from_xywh(71, y, 52, h),
            Ribbon2Btn::LayoutOrg => Rect::from_xywh(126, y, 44, h),
            Ribbon2Btn::LayoutFishbone => Rect::from_xywh(173, y, 72, h),
            Ribbon2Btn::AddChild => Rect::from_xywh(253, y, 56, h),
            Ribbon2Btn::AddSibling => Rect::from_xywh(312, y, 62, h),
            Ribbon2Btn::Fold => Rect::from_xywh(377, y, 44, h),
            Ribbon2Btn::Delete => Rect::from_xywh(424, y, 38, h),
            Ribbon2Btn::MoveUp => Rect::from_xywh(465, y, 32, h),
            Ribbon2Btn::MoveDown => Rect::from_xywh(500, y, 32, h),
            Ribbon2Btn::ZoomOut => Rect::from_xywh(540, y, 26, h),
            Ribbon2Btn::Fit => Rect::from_xywh(569, y, 36, h),
            Ribbon2Btn::ZoomIn => Rect::from_xywh(608, y, 26, h),
            Ribbon2Btn::SearchNext => Rect::from_xywh(824, y, 42, h),
            Ribbon2Btn::SearchClear => Rect::from_xywh(869, y, 23, h),
        }
    }

    pub const fn search_input_rect() -> Rect {
        Rect::from_xywh(642, 68, 178, 24)
    }

    // Right Inspector controls (inside x = 690..886, y = 130..564)
    pub const fn label_input_rect() -> Rect {
        Rect::from_xywh(690, 144, 196, 26)
    }

    pub const fn note_input_rect() -> Rect {
        Rect::from_xywh(690, 190, 196, 86)
    }

    pub const fn priority_btn_rect(p: Priority) -> Rect {
        let idx = match p {
            Priority::None => 0,
            Priority::P1 => 1,
            Priority::P2 => 2,
            Priority::P3 => 3,
        };
        Rect::from_xywh(690 + idx * 50, 298, 46, 24)
    }

    pub const fn progress_bar_rect() -> Rect {
        Rect::from_xywh(690, 344, 196, 10)
    }

    pub const fn progress_btn_rect(b: ProgressBtn) -> Rect {
        let idx = match b {
            ProgressBtn::Dec25 => 0,
            ProgressBtn::Inc25 => 1,
            ProgressBtn::ToggleDone => 2,
            ProgressBtn::Reset0 => 3,
        };
        Rect::from_xywh(690 + idx * 50, 360, 46, 24)
    }

    pub const fn branch_color_rect(idx: u8) -> Rect {
        Rect::from_xywh(690 + (idx as i32) * 33, 408, 28, 24)
    }

    pub const fn theme_btn_rect(t: ThemeId) -> Rect {
        let idx = match t {
            ThemeId::MidnightNeon => 0,
            ThemeId::OceanSlate => 1,
            ThemeId::ForestMint => 2,
            ThemeId::PaperLight => 3,
            ThemeId::WarmAmber => 4,
        };
        if idx < 3 {
            Rect::from_xywh(690 + idx * 66, 456, 62, 24)
        } else {
            Rect::from_xywh(690 + (idx - 3) * 99, 484, 95, 24)
        }
    }

    pub const fn inspector_fold_checkbox() -> Rect {
        Rect::from_xywh(690, 524, 196, 24)
    }
}

#[derive(Debug, Clone)]
struct UndoSnap {
    map: MindMap,
    selected_id: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct PanDrag {
    pub start_px: i32,
    pub start_py: i32,
    pub orig_pan_x: i32,
    pub orig_pan_y: i32,
}

pub struct MindStudioState {
    pub map: MindMap,
    pub selected_id: u32,
    pub pan_x: i32,
    pub pan_y: i32,
    pub zoom_pct: i32,
    pub outline_scroll: usize,
    pub focus: FocusTarget,
    pub path_input: String,
    pub search_query: String,
    pub search_cursor: usize,
    pub status_msg: String,
    pub status_is_err: bool,
    pub pan_drag: Option<PanDrag>,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<UndoSnap>,
    redo_stack: Vec<UndoSnap>,
    pub cached_layout: MapLayout,
}

impl MindStudioState {
    pub fn new() -> Self {
        let map = MindMap::preset_freemodos_roadmap();
        let cached_layout = compute_layout(&map);
        let (pan_x, pan_y, zoom_pct) = fit_viewport(cached_layout.bounds, UiLayout::canvas_rect());
        let mut sem_log = SemanticLogger::new("mindstudio");
        let start_detail = format!(
            "nodes={} layout={} theme={} zoom={}%",
            map.node_count(),
            map.layout.short_label(),
            map.theme.short_name(),
            zoom_pct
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
            "mindstudio",
            &start_detail,
        );
        Self {
            selected_id: map.root_id,
            map,
            pan_x,
            pan_y,
            zoom_pct,
            outline_scroll: 0,
            focus: FocusTarget::Canvas,
            path_input: String::from(DEFAULT_PROJECT_PATH),
            search_query: String::new(),
            search_cursor: 0,
            status_msg: String::from(
                "Ready — Tab: Child | Enter: Sibling | Space: Fold | Drag canvas to pan",
            ),
            status_is_err: false,
            pan_drag: None,
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            cached_layout,
        }
    }

    pub fn recompute_layout(&mut self) {
        self.cached_layout = compute_layout(&self.map);
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_err: bool) {
        self.status_msg = msg.into();
        self.status_is_err = is_err;
    }

    fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnap {
            map: self.map.clone(),
            selected_id: self.selected_id,
        });
        self.redo_stack.clear();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn undo(&mut self) -> bool {
        let Some(snap) = self.undo_stack.pop() else {
            self.set_status("Nothing to undo", false);
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(UndoSnap {
            map: self.map.clone(),
            selected_id: self.selected_id,
        });
        self.map = snap.map;
        self.selected_id = snap.selected_id;
        self.recompute_layout();
        self.set_status(format!("Undo ({} steps left)", self.undo_stack.len()), false);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(snap) = self.redo_stack.pop() else {
            self.set_status("Nothing to redo", false);
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(UndoSnap {
            map: self.map.clone(),
            selected_id: self.selected_id,
        });
        self.map = snap.map;
        self.selected_id = snap.selected_id;
        self.recompute_layout();
        self.set_status(format!("Redo ({} steps left)", self.redo_stack.len()), false);
        true
    }

    pub fn set_layout_mode(&mut self, mode: LayoutMode) {
        if self.map.layout != mode {
            self.push_undo();
            self.map.layout = mode;
            self.recompute_layout();
            self.fit_view();
            self.set_status(format!("Layout -> {}", mode.display_name()), false);
        }
    }

    pub fn set_theme(&mut self, theme: ThemeId) {
        self.map.theme = theme;
        self.set_status(format!("Theme -> {}", theme.display_name()), false);
    }

    pub fn cycle_theme(&mut self) {
        let next = self.map.theme.next();
        self.set_theme(next);
    }

    pub fn fit_view(&mut self) {
        let (px, py, z) = fit_viewport(self.cached_layout.bounds, UiLayout::canvas_rect());
        self.pan_x = px;
        self.pan_y = py;
        self.zoom_pct = z;
    }

    pub fn zoom_step(&mut self, delta: i32) {
        self.set_zoom_pct(self.zoom_pct + delta);
    }

    pub fn set_zoom_pct(&mut self, pct: i32) {
        self.zoom_pct = pct.clamp(25, 200);
        self.set_status(format!("Zoom: {}%", self.zoom_pct), false);
    }

    pub fn pan_by(&mut self, dx: i32, dy: i32) {
        self.pan_x = self.pan_x.saturating_add(dx).clamp(-4000, 4000);
        self.pan_y = self.pan_y.saturating_add(dy).clamp(-4000, 4000);
        self.set_status(format!("Pan: ({}, {})", self.pan_x, self.pan_y), false);
    }

    pub fn set_selected_progress(&mut self, pct: u8) {
        let clamped = pct.min(100);
        self.push_undo();
        if let Some(n) = self.map.node_mut(self.selected_id) {
            n.progress = clamped;
        }
        self.recompute_layout();
        if clamped == 100 {
            self.set_status("Progress -> Done (100%)", false);
        } else {
            self.set_status(format!("Progress -> {clamped}%"), false);
        }
    }

    pub fn set_fold(&mut self, id: u32, collapsed: bool) -> bool {
        let Some(node) = self.map.node(id) else {
            return false;
        };
        if node.children.is_empty() {
            self.set_status("Selected node has no children to fold", false);
            return false;
        }
        if node.collapsed != collapsed {
            return self.toggle_fold(id);
        }
        true
    }

    pub fn select_outline_step(&mut self, delta: i32) -> bool {
        let rows = self.visible_outline();
        if rows.is_empty() {
            return false;
        }
        let cur = rows
            .iter()
            .position(|r| r.id == self.selected_id)
            .unwrap_or(0);
        let len = rows.len() as i32;
        let next = ((cur as i32 + delta).rem_euclid(len)) as usize;
        let target = rows[next].id;
        if next < self.outline_scroll {
            self.outline_scroll = next;
        } else if next >= self.outline_scroll + MAX_VIS_OUTLINE {
            self.outline_scroll = next + 1 - MAX_VIS_OUTLINE;
        }
        self.select_node(target, true)
    }

    pub fn center_on_node(&mut self, id: u32) {
        if let Some(ng) = self.cached_layout.find_node(id) {
            self.pan_x = -(ng.rect.left + ng.rect.right) / 2;
            self.pan_y = -(ng.rect.top + ng.rect.bottom) / 2;
        }
    }

    pub fn select_node(&mut self, id: u32, center: bool) -> bool {
        if self.map.node(id).is_none() {
            return false;
        }
        self.map.reveal_node(id);
        self.selected_id = id;
        self.recompute_layout();
        if center {
            self.center_on_node(id);
        }
        true
    }

    pub fn add_child(&mut self, label: Option<&str>) -> Option<u32> {
        self.push_undo();
        let default_lbl = format!("Subtopic {}", self.map.next_id);
        let text = label.unwrap_or(&default_lbl);
        let nid = self.map.add_child(self.selected_id, text)?;
        self.selected_id = nid;
        self.recompute_layout();
        self.center_on_node(nid);
        self.set_status(format!("Added child '{text}' (#{nid})"), false);
        Some(nid)
    }

    pub fn add_sibling(&mut self, label: Option<&str>) -> Option<u32> {
        self.push_undo();
        let default_lbl = format!("Topic {}", self.map.next_id);
        let text = label.unwrap_or(&default_lbl);
        let nid = self.map.add_sibling(self.selected_id, text)?;
        self.selected_id = nid;
        self.recompute_layout();
        self.center_on_node(nid);
        self.set_status(format!("Added sibling '{text}' (#{nid})"), false);
        Some(nid)
    }

    pub fn delete_selected_subtree(&mut self) -> bool {
        if self.selected_id == self.map.root_id {
            self.set_status("Cannot delete central root topic", true);
            self.sem_log.log_error(
                now_ms(),
                208,
                "node.delete",
                "root",
                "cannot delete central root topic",
            );
            return false;
        }
        self.push_undo();
        let removed_id = self.selected_id;
        if let Some(next_sel) = self.map.delete_subtree(removed_id) {
            self.selected_id = next_sel;
            self.recompute_layout();
            self.set_status(format!("Deleted subtree #{removed_id}"), false);
            true
        } else {
            false
        }
    }

    pub fn toggle_fold(&mut self, id: u32) -> bool {
        if self.map.node(id).map(|n| n.children.is_empty()).unwrap_or(true) {
            self.set_status("Selected node has no children to fold", false);
            return false;
        }
        self.push_undo();
        if self.map.toggle_collapse(id) {
            self.recompute_layout();
            let collapsed = self.map.node(id).map(|n| n.collapsed).unwrap_or(false);
            self.set_status(
                if collapsed {
                    format!("Collapsed branch #{id}")
                } else {
                    format!("Expanded branch #{id}")
                },
                false,
            );
            true
        } else {
            false
        }
    }

    pub fn expand_all(&mut self) {
        self.push_undo();
        self.map.set_all_collapsed(false);
        self.recompute_layout();
        self.fit_view();
        self.set_status("Expanded all branches", false);
    }

    pub fn collapse_all(&mut self) {
        self.push_undo();
        self.map.set_all_collapsed(true);
        self.selected_id = self.map.root_id;
        self.recompute_layout();
        self.fit_view();
        self.set_status("Collapsed all top-level branches", false);
    }

    pub fn reorder_selected(&mut self, move_up: bool) -> bool {
        if self.selected_id == self.map.root_id {
            self.set_status("Root cannot be re-ordered", false);
            return false;
        }
        self.push_undo();
        if self.map.reorder_sibling(self.selected_id, move_up) {
            self.recompute_layout();
            self.set_status(
                if move_up {
                    "Moved branch up"
                } else {
                    "Moved branch down"
                },
                false,
            );
            true
        } else {
            self.undo_stack.pop();
            self.set_status("Branch already at boundary", false);
            false
        }
    }

    pub fn set_selected_label(&mut self, text: &str) {
        self.push_undo();
        let clean = crate::model::sanitize_single_line(text, MAX_LABEL_LEN);
        let is_root = self.selected_id == self.map.root_id;
        if let Some(n) = self.map.node_mut(self.selected_id) {
            n.label = if clean.is_empty() {
                String::from("Topic")
            } else {
                clean.clone()
            };
        }
        if is_root && !clean.is_empty() {
            self.map.title = clean;
        }
        self.recompute_layout();
    }

    pub fn set_selected_note(&mut self, text: &str) {
        self.push_undo();
        let clean = crate::model::truncate_utf8(text, MAX_NOTE_LEN);
        if let Some(n) = self.map.node_mut(self.selected_id) {
            n.note = clean;
        }
    }

    pub fn set_selected_priority(&mut self, p: Priority) {
        self.push_undo();
        if let Some(n) = self.map.node_mut(self.selected_id) {
            n.priority = p;
        }
        self.recompute_layout();
        self.set_status(format!("Priority -> {}", p.label()), false);
    }

    pub fn apply_progress_btn(&mut self, btn: ProgressBtn) {
        self.push_undo();
        let mut new_val = 0u8;
        if let Some(n) = self.map.node_mut(self.selected_id) {
            n.progress = match btn {
                ProgressBtn::Dec25 => n.progress.saturating_sub(25),
                ProgressBtn::Inc25 => n.progress.saturating_add(25).min(100),
                ProgressBtn::ToggleDone => {
                    if n.progress == 100 {
                        0
                    } else {
                        100
                    }
                }
                ProgressBtn::Reset0 => 0,
            };
            new_val = n.progress;
        }
        self.recompute_layout();
        if new_val == 100 {
            self.set_status("Progress -> Done (100%)", false);
        } else {
            self.set_status(format!("Progress -> {new_val}%"), false);
        }
    }

    pub fn set_selected_branch_color(&mut self, color_idx: u8) {
        self.push_undo();
        self.map.set_branch_color(self.selected_id, color_idx);
        self.recompute_layout();
        self.set_status(
            format!(
                "Branch color -> {}",
                crate::model::BRANCH_COLOR_NAMES[(color_idx as usize) % 6]
            ),
            false,
        );
    }

    pub fn search_matches(&self) -> Vec<u32> {
        self.map.search_matches(&self.search_query)
    }

    pub fn jump_next_search_match(&mut self) -> Option<u32> {
        let matches = self.search_matches();
        if matches.is_empty() {
            if !self.search_query.trim().is_empty() {
                self.set_status(format!("No match for '{}'", self.search_query.trim()), true);
            }
            return None;
        }
        let idx = self.search_cursor % matches.len();
        let target = matches[idx];
        self.search_cursor = (idx + 1) % matches.len();
        self.select_node(target, true);
        let lbl = self
            .map
            .node(target)
            .map(|n| n.label.clone())
            .unwrap_or_default();
        self.set_status(
            format!("Match {}/{}: {}", idx + 1, matches.len(), lbl),
            false,
        );
        Some(target)
    }

    pub fn set_search_query(&mut self, q: &str) {
        self.search_query = crate::model::sanitize_single_line(q, 64);
        self.search_cursor = 0;
        if !self.search_query.trim().is_empty() {
            let _ = self.jump_next_search_match();
        }
    }

    pub fn clear_search(&mut self) {
        self.search_query.clear();
        self.search_cursor = 0;
        self.set_status("Search cleared", false);
    }

    pub fn visible_outline(&self) -> Vec<OutlineRow> {
        self.map.visible_outline()
    }

    pub fn insert_char(&mut self, ch: char) -> bool {
        match self.focus {
            FocusTarget::PathInput => {
                if self.path_input.len() < 128 && !ch.is_control() {
                    self.path_input.push(ch);
                    return true;
                }
                false
            }
            FocusTarget::SearchInput => {
                if self.search_query.len() < 64 && !ch.is_control() {
                    self.search_query.push(ch);
                    self.search_cursor = 0;
                    return true;
                }
                false
            }
            FocusTarget::LabelInput => {
                if !ch.is_control() {
                    let is_root = self.selected_id == self.map.root_id;
                    if let Some(n) = self.map.node_mut(self.selected_id) {
                        if n.label.len() + ch.len_utf8() <= MAX_LABEL_LEN {
                            n.label.push(ch);
                            if is_root {
                                self.map.title = n.label.clone();
                            }
                            self.recompute_layout();
                            return true;
                        }
                    }
                }
                false
            }
            FocusTarget::NoteInput => {
                if let Some(n) = self.map.node_mut(self.selected_id) {
                    if n.note.len() + ch.len_utf8() <= MAX_NOTE_LEN {
                        n.note.push(ch);
                        return true;
                    }
                }
                false
            }
            FocusTarget::Canvas => false,
        }
    }

    pub fn backspace(&mut self) -> bool {
        match self.focus {
            FocusTarget::PathInput => self.path_input.pop().is_some(),
            FocusTarget::SearchInput => {
                let changed = self.search_query.pop().is_some();
                if changed {
                    self.search_cursor = 0;
                }
                changed
            }
            FocusTarget::LabelInput => {
                let is_root = self.selected_id == self.map.root_id;
                let changed = self
                    .map
                    .node_mut(self.selected_id)
                    .map(|n| n.label.pop().is_some())
                    .unwrap_or(false);
                if changed {
                    if is_root {
                        if let Some(lbl) = self.map.node(self.selected_id).map(|n| n.label.clone()) {
                            if !lbl.is_empty() {
                                self.map.title = lbl;
                            }
                        }
                    }
                    self.recompute_layout();
                }
                changed
            }
            FocusTarget::NoteInput => self
                .map
                .node_mut(self.selected_id)
                .map(|n| n.note.pop().is_some())
                .unwrap_or(false),
            FocusTarget::Canvas => false,
        }
    }

    // ---- FsBackend Save / Load / Export / Import ----

    fn export_path(&self, filename: &str) -> String {
        let dir = studio_io::parent_dir(&self.path_input)
            .unwrap_or_else(|| String::from(DEFAULT_EXPORT_DIR));
        let clean = dir.trim_end_matches('/');
        if clean.is_empty() {
            format!("/{filename}")
        } else {
            format!("{clean}/{filename}")
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn save_project<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.save_project_as(fs, LogActor::App)
    }

    pub fn save_project_as<F: FsBackend>(&mut self, fs: &mut F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = if self.path_input.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.path_input.trim().into()
        };
        let json = serialize_mind_json(
            &self.map,
            self.selected_id,
            self.pan_x,
            self.pan_y,
            self.zoom_pct,
        );
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Saved .mind.json ({} B) -> {path}", json.len()), false);
                self.sem_log.log_file(
                    ts,
                    actor,
                    "mind.save",
                    &path,
                    &format!("{}B {} nodes", json.len(), self.map.node_count()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Save failed: {e}"), true);
                self.sem_log.log_error(ts, 101, "mind.save", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn load_project<F: FsBackend>(&mut self, fs: &F) -> bool {
        self.load_project_as(fs, LogActor::App)
    }

    pub fn load_project_as<F: FsBackend>(&mut self, fs: &F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = if self.path_input.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.path_input.trim().into()
        };
        let raw = match fs.read_file(&path, 2 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Load failed: {e}"), true);
                self.sem_log.log_error(ts, 102, "mind.load", &path, &e);
                return false;
            }
        };
        let Ok(text) = core::str::from_utf8(&raw) else {
            self.set_status("Load failed: invalid UTF-8", true);
            self.sem_log
                .log_error(ts, 102, "mind.load", &path, "invalid UTF-8");
            return false;
        };
        match parse_mind_json(text) {
            Ok(loaded) => {
                self.push_undo();
                self.map = loaded.map;
                self.selected_id = loaded.selected_id;
                self.pan_x = loaded.pan_x;
                self.pan_y = loaded.pan_y;
                self.zoom_pct = loaded.zoom_pct;
                self.recompute_layout();
                self.set_status(
                    format!("Loaded {} nodes from {path}", self.map.node_count()),
                    false,
                );
                self.sem_log.log_file(
                    ts,
                    actor,
                    "mind.load",
                    &path,
                    &format!("{} nodes", self.map.node_count()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Parse .mind.json failed: {e}"), true);
                self.sem_log.log_error(ts, 102, "mind.load", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn export_opml_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.export_opml_file_as(fs, LogActor::App)
    }

    pub fn export_opml_file_as<F: FsBackend>(&mut self, fs: &mut F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = self.export_path("map.opml");
        let xml = export_opml(&self.map);
        match fs.write_file(&path, xml.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported OPML 2.0 ({} B) -> {path}", xml.len()), false);
                self.sem_log.log_file(
                    ts,
                    actor,
                    "opml.export",
                    &path,
                    &format!("{}B {} nodes", xml.len(), self.map.node_count()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export OPML failed: {e}"), true);
                self.sem_log.log_error(ts, 104, "opml.export", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn import_opml_file<F: FsBackend>(&mut self, fs: &F, override_path: Option<&str>) -> bool {
        self.import_opml_file_as(fs, override_path, LogActor::App)
    }

    pub fn import_opml_file_as<F: FsBackend>(
        &mut self,
        fs: &F,
        override_path: Option<&str>,
        actor: LogActor,
    ) -> bool {
        let ts = now_ms();
        let path = override_path
            .map(String::from)
            .unwrap_or_else(|| {
                if self.path_input.trim().ends_with(".opml") {
                    String::from(self.path_input.trim())
                } else {
                    self.export_path("map.opml")
                }
            });
        let raw = match fs.read_file(&path, 2 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(format!("Import OPML failed: {e}"), true);
                self.sem_log.log_error(ts, 103, "opml.import", &path, &e);
                return false;
            }
        };
        let Ok(text) = core::str::from_utf8(&raw) else {
            self.set_status("Import OPML failed: invalid UTF-8", true);
            self.sem_log
                .log_error(ts, 103, "opml.import", &path, "invalid UTF-8");
            return false;
        };
        match import_opml(text) {
            Ok(new_map) => {
                self.push_undo();
                let theme = self.map.theme;
                self.map = new_map;
                self.map.theme = theme;
                self.selected_id = self.map.root_id;
                self.recompute_layout();
                self.fit_view();
                self.set_status(
                    format!("Imported OPML ({} nodes) from {path}", self.map.node_count()),
                    false,
                );
                self.sem_log.log_file(
                    ts,
                    actor,
                    "opml.import",
                    &path,
                    &format!("{} nodes", self.map.node_count()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("OPML parse error: {e}"), true);
                self.sem_log.log_error(ts, 103, "opml.import", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn export_mermaid_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.export_mermaid_file_as(fs, LogActor::App)
    }

    pub fn export_mermaid_file_as<F: FsBackend>(&mut self, fs: &mut F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = self.export_path("map.mmd");
        let mmd = export_mermaid(&self.map);
        match fs.write_file(&path, mmd.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported Mermaid ({} B) -> {path}", mmd.len()), false);
                self.sem_log.log_file(
                    ts,
                    actor,
                    "mmd.export",
                    &path,
                    &format!("{}B", mmd.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export Mermaid failed: {e}"), true);
                self.sem_log.log_error(ts, 105, "mmd.export", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn export_svg_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.export_svg_file_as(fs, LogActor::App)
    }

    pub fn export_svg_file_as<F: FsBackend>(&mut self, fs: &mut F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = self.export_path("map.svg");
        let svg = export_svg(&self.map);
        match fs.write_file(&path, svg.as_bytes()) {
            Ok(()) => {
                self.set_status(format!("Exported SVG 1.1 ({} B) -> {path}", svg.len()), false);
                self.sem_log.log_file(
                    ts,
                    actor,
                    "svg.export",
                    &path,
                    &format!("{}B", svg.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export SVG failed: {e}"), true);
                self.sem_log.log_error(ts, 106, "svg.export", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn export_png_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.export_png_file_as(fs, LogActor::App)
    }

    pub fn export_png_file_as<F: FsBackend>(&mut self, fs: &mut F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = self.export_path("map.png");
        let png = export_png(&self.map);
        match fs.write_file(&path, &png) {
            Ok(()) => {
                self.set_status(format!("Exported PNG ({} B) -> {path}", png.len()), false);
                self.sem_log.log_file(
                    ts,
                    actor,
                    "png.export",
                    &path,
                    &format!("{}B", png.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export PNG failed: {e}"), true);
                self.sem_log.log_error(ts, 107, "png.export", &path, &e);
                false
            }
        }
    }

    #[cfg(not(target_os = "none"))]
    pub fn export_pdf_file<F: FsBackend>(&mut self, fs: &mut F) -> bool {
        self.export_pdf_file_as(fs, LogActor::App)
    }

    pub fn export_pdf_file_as<F: FsBackend>(&mut self, fs: &mut F, actor: LogActor) -> bool {
        let ts = now_ms();
        let path = self.export_path("map.pdf");
        let pdf = export_pdf(&self.map);
        match fs.write_file(&path, &pdf) {
            Ok(()) => {
                self.set_status(format!("Exported PDF 1.4 ({} B) -> {path}", pdf.len()), false);
                self.sem_log.log_file(
                    ts,
                    actor,
                    "pdf.export",
                    &path,
                    &format!("{}B", pdf.len()),
                );
                true
            }
            Err(e) => {
                self.set_status(format!("Export PDF failed: {e}"), true);
                self.sem_log.log_error(ts, 108, "pdf.export", &path, &e);
                false
            }
        }
    }

    // ---- Hit Testing ----

    pub fn hit_test(&self, x: i32, y: i32) -> Option<HitTarget> {
        for btn in Ribbon1Btn::ALL {
            if UiLayout::ribbon1_rect(btn).contains_point(x, y) {
                return Some(HitTarget::Ribbon1(btn));
            }
        }
        if UiLayout::path_input_rect().contains_point(x, y) {
            return Some(HitTarget::PathInput);
        }
        for btn in Ribbon2Btn::ALL {
            if UiLayout::ribbon2_rect(btn).contains_point(x, y) {
                return Some(HitTarget::Ribbon2(btn));
            }
        }
        if UiLayout::search_input_rect().contains_point(x, y) {
            return Some(HitTarget::SearchInput);
        }
        if UiLayout::outline_expand_btn().contains_point(x, y) {
            return Some(HitTarget::ExpandAll);
        }
        if UiLayout::outline_collapse_btn().contains_point(x, y) {
            return Some(HitTarget::CollapseAll);
        }
        if UiLayout::outline_panel().contains_point(x, y) {
            let rows = self.visible_outline();
            let end = (self.outline_scroll + MAX_VIS_OUTLINE).min(rows.len());
            for (vis, row) in rows[self.outline_scroll..end].iter().enumerate() {
                if row.has_children && UiLayout::outline_fold_rect(vis).contains_point(x, y) {
                    return Some(HitTarget::OutlineFold(self.outline_scroll + vis));
                }
                if UiLayout::outline_row_rect(vis).contains_point(x, y) {
                    return Some(HitTarget::OutlineRow(self.outline_scroll + vis));
                }
            }
        }

        // Right Inspector controls
        if UiLayout::label_input_rect().contains_point(x, y) {
            return Some(HitTarget::LabelInput);
        }
        if UiLayout::note_input_rect().contains_point(x, y) {
            return Some(HitTarget::NoteInput);
        }
        for p in Priority::ALL {
            if UiLayout::priority_btn_rect(p).contains_point(x, y) {
                return Some(HitTarget::PriorityBtn(p));
            }
        }
        for b in ProgressBtn::ALL {
            if UiLayout::progress_btn_rect(b).contains_point(x, y) {
                return Some(HitTarget::ProgressBtn(b));
            }
        }
        for ci in 0..6u8 {
            if UiLayout::branch_color_rect(ci).contains_point(x, y) {
                return Some(HitTarget::BranchColor(ci));
            }
        }
        for t in ThemeId::ALL {
            if UiLayout::theme_btn_rect(t).contains_point(x, y) {
                return Some(HitTarget::ThemeBtn(t));
            }
        }
        if UiLayout::inspector_fold_checkbox().contains_point(x, y) {
            return Some(HitTarget::InspectorFoldCheck);
        }

        // Mindmap Canvas nodes & fold badges
        let vp = UiLayout::canvas_rect();
        if vp.contains_point(x, y) {
            for ng in self.cached_layout.nodes.iter().rev() {
                let sr = screen_node_rect(ng, vp, self.pan_x, self.pan_y, self.zoom_pct);
                if ng.has_children {
                    let bw = if ng.hidden_count >= 10 {
                        28
                    } else if ng.hidden_count > 0 {
                        22
                    } else {
                        16
                    };
                    let br = screen_fold_badge_rect(ng, sr, bw, 16);
                    let hit_br = Rect::new(br.left - 3, br.top - 3, br.right + 3, br.bottom + 3);
                    if hit_br.contains_point(x, y) {
                        return Some(HitTarget::CanvasFold(ng.id));
                    }
                }
                if sr.contains_point(x, y) {
                    return Some(HitTarget::CanvasNode(ng.id));
                }
            }
            return Some(HitTarget::CanvasEmpty);
        }

        None
    }

    pub fn begin_pan(&mut self, px: i32, py: i32) {
        self.pan_drag = Some(PanDrag {
            start_px: px,
            start_py: py,
            orig_pan_x: self.pan_x,
            orig_pan_y: self.pan_y,
        });
    }

    pub fn update_pan(&mut self, px: i32, py: i32) -> bool {
        let Some(d) = self.pan_drag else {
            return false;
        };
        let z = self.zoom_pct.max(25);
        self.pan_x = d.orig_pan_x + ((px - d.start_px) * 100) / z;
        self.pan_y = d.orig_pan_y + ((py - d.start_py) * 100) / z;
        true
    }

    pub fn end_pan(&mut self) {
        self.pan_drag = None;
    }
}
