//! Pure-Rust layout geometry, hit-testing, state management, format export (GIF89a, PNG,
//! PNG Sprite Strip, `.ecomp`), and `FsBackend` I/O for EffectStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::{encode_animated_gif, encode_png, FsBackend, RgbaImage};

use crate::comp::{Composition, LayerKind};
use crate::ecomp::{read_ecomp, write_ecomp};
use crate::vfx::{VfxKind, VfxStack};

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

pub const TITLEBAR_H: i32 = 32;

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 48;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const TIMELINE_VISIBLE: usize = 5;
pub const FILES_VISIBLE: usize = 6;
pub const STRIP_FRAMES: usize = 8;

pub const LAYER_PALETTE: [(u32, u32); 6] = [
    (RgbaImage::pack(56, 189, 248, 255), RgbaImage::pack(167, 139, 250, 255)), // Cyan / Violet
    (RgbaImage::pack(244, 114, 182, 255), RgbaImage::pack(56, 189, 248, 255)), // Rose / Sky
    (RgbaImage::pack(52, 211, 153, 255), RgbaImage::pack(14, 165, 233, 255)),  // Emerald / Teal
    (RgbaImage::pack(251, 191, 36, 255), RgbaImage::pack(244, 114, 182, 255)), // Amber / Pink
    (RgbaImage::pack(248, 113, 113, 255), RgbaImage::pack(251, 146, 60, 255)), // Crimson / Orange
    (RgbaImage::pack(241, 248, 255, 255), RgbaImage::pack(56, 189, 248, 255)), // White / Cyan
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Transform,
    VfxStack,
    Project,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Canvas,
    Filename,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropField {
    PosX,
    PosY,
    Scale,
    Rotation,
    Opacity,
}

impl PropField {
    pub const ALL: [PropField; 5] = [
        PropField::PosX,
        PropField::PosY,
        PropField::Scale,
        PropField::Rotation,
        PropField::Opacity,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            PropField::PosX => "Pos X",
            PropField::PosY => "Pos Y",
            PropField::Scale => "Scale",
            PropField::Rotation => "Rotation",
            PropField::Opacity => "Opacity",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerVfxKind {
    Bloom,
    Chromatic,
    Blur,
    Wave,
}

impl LayerVfxKind {
    pub const ALL: [LayerVfxKind; 4] = [
        LayerVfxKind::Bloom,
        LayerVfxKind::Chromatic,
        LayerVfxKind::Blur,
        LayerVfxKind::Wave,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            LayerVfxKind::Bloom => "Layer Bloom",
            LayerVfxKind::Chromatic => "Layer Chrom",
            LayerVfxKind::Blur => "Layer Blur",
            LayerVfxKind::Wave => "Layer Wave",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            LayerVfxKind::Bloom => "L-Bloom",
            LayerVfxKind::Chromatic => "L-Chrom",
            LayerVfxKind::Blur => "L-Blur",
            LayerVfxKind::Wave => "L-Wave",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeFileEntry {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub badge: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Row 1 Toolbar
    NewComp,
    SaveEcomp,
    LoadEcomp,
    ResetDemo,
    ExportGif,
    ExportPng,
    ExportStrip,
    Undo,
    Redo,
    TransportStart,
    TransportPrev,
    TransportPlay,
    TransportNext,
    CycleFps,
    // Row 2 Layer & Keyframe Strip
    AddLayer(LayerKind),
    LayerDup,
    LayerUp,
    LayerDown,
    LayerMute,
    LayerSolo,
    LayerDel,
    KeyAdd,
    KeyDel,
    CycleEasing,
    // Viewport & Timeline
    Viewport,
    TimelineRuler,
    TimelineRow(usize),
    // Right Inspector Tabs & Persistent Filename
    TabTransform,
    TabVfx,
    TabProject,
    FilenameBox,
    // Transform Tab
    BlendCycle,
    PropDec(PropField),
    PropInc(PropField),
    LayerVfxToggle(LayerVfxKind),
    LayerColor(usize),
    // VFX Stack Tab
    VfxReset,
    VfxPreset,
    VfxToggle(VfxKind),
    VfxDec(VfxKind),
    VfxInc(VfxKind),
    // Project Tab
    RefreshFiles,
    FileRow(usize),
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub app_control: Rect,
    // Row 1 Toolbar
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_save: Rect,
    pub btn_load: Rect,
    pub btn_demo: Rect,
    pub btn_exp_gif: Rect,
    pub btn_exp_png: Rect,
    pub btn_exp_strip: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_start: Rect,
    pub btn_prev: Rect,
    pub btn_play: Rect,
    pub btn_next: Rect,
    pub btn_fps: Rect,
    pub info_pill: Rect,

    // Row 2 Layer & Keyframe Strip
    pub strip_bar: Rect,
    pub add_layer_btns: [(LayerKind, Rect); 5],
    pub btn_layer_dup: Rect,
    pub btn_layer_up: Rect,
    pub btn_layer_down: Rect,
    pub btn_layer_mute: Rect,
    pub btn_layer_solo: Rect,
    pub btn_layer_del: Rect,
    pub btn_key_add: Rect,
    pub btn_key_del: Rect,
    pub btn_easing: Rect,

    // Viewport & Timeline
    pub viewport: Rect,
    pub comp_display: Rect,
    pub timeline_panel: Rect,
    pub timeline_ruler: Rect,
    pub timeline_rows: [Rect; TIMELINE_VISIBLE],
    pub timeline_lanes: [Rect; TIMELINE_VISIBLE],

    // Right Sidebar
    pub sidebar: Rect,
    pub tab_transform: Rect,
    pub tab_vfx: Rect,
    pub tab_project: Rect,
    pub filename_box: Rect,

    // Transform Tab
    pub btn_blend: Rect,
    pub prop_rows: [(PropField, Rect, Rect, Rect); 5], // (field, row, minus, plus)
    pub key_info_box: Rect,
    pub layer_vfx_btns: [(LayerVfxKind, Rect); 4],
    pub color_swatches: [Rect; 6],

    // VFX Stack Tab
    pub btn_vfx_reset: Rect,
    pub btn_vfx_preset: Rect,
    pub vfx_rows: [(VfxKind, Rect, Rect, Rect, Rect); 7], // (kind, card, toggle, dec, inc)

    // Project Tab
    pub btn_proj_save: Rect,
    pub btn_proj_load: Rect,
    pub btn_proj_gif: Rect,
    pub btn_proj_png: Rect,
    pub btn_proj_strip: Rect,
    pub btn_refresh_files: Rect,
    pub file_list_rect: Rect,
    pub file_rows: [Rect; FILES_VISIBLE],

    // Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let app_control = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
    let toolbar = Rect::from_xywh(8, 36, 884, 32);
    let btn_new = Rect::from_xywh(14, 40, 42, 24);
    let btn_save = Rect::from_xywh(60, 40, 48, 24);
    let btn_load = Rect::from_xywh(112, 40, 48, 24);
    let btn_demo = Rect::from_xywh(164, 40, 48, 24);

    let btn_exp_gif = Rect::from_xywh(220, 40, 68, 24);
    let btn_exp_png = Rect::from_xywh(292, 40, 66, 24);
    let btn_exp_strip = Rect::from_xywh(362, 40, 74, 24);

    let btn_undo = Rect::from_xywh(444, 40, 46, 24);
    let btn_redo = Rect::from_xywh(494, 40, 46, 24);

    let btn_start = Rect::from_xywh(548, 40, 28, 24);
    let btn_prev = Rect::from_xywh(580, 40, 26, 24);
    let btn_play = Rect::from_xywh(610, 40, 58, 24);
    let btn_next = Rect::from_xywh(672, 40, 26, 24);
    let btn_fps = Rect::from_xywh(702, 40, 66, 24);
    let info_pill = Rect::from_xywh(774, 40, 112, 24);

    let strip_bar = Rect::from_xywh(8, 72, 884, 28);
    let add_layer_btns = [
        (LayerKind::Shape, Rect::from_xywh(14, 75, 54, 22)),
        (LayerKind::OrbitRing, Rect::from_xywh(72, 75, 50, 22)),
        (LayerKind::TitleBanner, Rect::from_xywh(126, 75, 52, 22)),
        (LayerKind::ParticleEmitter, Rect::from_xywh(182, 75, 50, 22)),
        (LayerKind::GlowOrb, Rect::from_xywh(236, 75, 48, 22)),
    ];
    let btn_layer_dup = Rect::from_xywh(292, 75, 40, 22);
    let btn_layer_up = Rect::from_xywh(336, 75, 34, 22);
    let btn_layer_down = Rect::from_xywh(374, 75, 38, 22);
    let btn_layer_mute = Rect::from_xywh(416, 75, 48, 22);
    let btn_layer_solo = Rect::from_xywh(468, 75, 46, 22);
    let btn_layer_del = Rect::from_xywh(518, 75, 40, 22);

    let btn_key_add = Rect::from_xywh(568, 75, 72, 22);
    let btn_key_del = Rect::from_xywh(644, 75, 52, 22);
    let btn_easing = Rect::from_xywh(700, 75, 186, 22);

    let viewport = Rect::from_xywh(8, 104, 612, 298);
    let comp_display = Rect::from_xywh(74, 118, 480, 270);

    let timeline_panel = Rect::from_xywh(8, 406, 612, 162);
    let timeline_ruler = Rect::from_xywh(180, 410, 434, 22);
    let mut timeline_rows = [Rect::from_xywh(0, 0, 1, 1); TIMELINE_VISIBLE];
    let mut timeline_lanes = [Rect::from_xywh(0, 0, 1, 1); TIMELINE_VISIBLE];
    for i in 0..TIMELINE_VISIBLE {
        let ry = 436 + (i as i32) * 26;
        timeline_rows[i] = Rect::from_xywh(14, ry, 600, 24);
        timeline_lanes[i] = Rect::from_xywh(180, ry, 434, 24);
    }

    let sidebar = Rect::from_xywh(626, 104, 266, 464);
    let tab_transform = Rect::from_xywh(632, 110, 84, 24);
    let tab_vfx = Rect::from_xywh(719, 110, 84, 24);
    let tab_project = Rect::from_xywh(806, 110, 80, 24);
    let filename_box = Rect::from_xywh(672, 535, 212, 26);

    let btn_blend = Rect::from_xywh(634, 142, 250, 24);
    let mut prop_rows = [(PropField::PosX, Rect::from_xywh(0, 0, 1, 1), Rect::from_xywh(0, 0, 1, 1), Rect::from_xywh(0, 0, 1, 1)); 5];
    for (i, &field) in PropField::ALL.iter().enumerate() {
        let ry = 174 + (i as i32) * 34;
        prop_rows[i] = (
            field,
            Rect::from_xywh(634, ry, 250, 28),
            Rect::from_xywh(810, ry + 3, 34, 22),
            Rect::from_xywh(848, ry + 3, 34, 22),
        );
    }
    let key_info_box = Rect::from_xywh(634, 346, 250, 38);
    let layer_vfx_btns = [
        (LayerVfxKind::Bloom, Rect::from_xywh(634, 412, 122, 26)),
        (LayerVfxKind::Chromatic, Rect::from_xywh(762, 412, 122, 26)),
        (LayerVfxKind::Blur, Rect::from_xywh(634, 444, 122, 26)),
        (LayerVfxKind::Wave, Rect::from_xywh(762, 444, 122, 26)),
    ];
    let mut color_swatches = [Rect::from_xywh(0, 0, 1, 1); 6];
    for i in 0..6 {
        color_swatches[i] = Rect::from_xywh(634 + (i as i32) * 42, 496, 36, 24);
    }

    let btn_vfx_reset = Rect::from_xywh(634, 142, 122, 24);
    let btn_vfx_preset = Rect::from_xywh(762, 142, 122, 24);
    let mut vfx_rows = [(
        VfxKind::Bloom,
        Rect::from_xywh(0, 0, 1, 1),
        Rect::from_xywh(0, 0, 1, 1),
        Rect::from_xywh(0, 0, 1, 1),
        Rect::from_xywh(0, 0, 1, 1),
    ); 7];
    for (i, &kind) in VfxKind::ALL.iter().enumerate() {
        let ry = 174 + (i as i32) * 48;
        vfx_rows[i] = (
            kind,
            Rect::from_xywh(634, ry, 250, 42),
            Rect::from_xywh(640, ry + 8, 94, 26),
            Rect::from_xywh(806, ry + 8, 34, 26),
            Rect::from_xywh(844, ry + 8, 34, 26),
        );
    }

    let btn_proj_save = Rect::from_xywh(634, 142, 122, 26);
    let btn_proj_load = Rect::from_xywh(762, 142, 122, 26);
    let btn_proj_gif = Rect::from_xywh(634, 174, 250, 26);
    let btn_proj_png = Rect::from_xywh(634, 206, 122, 26);
    let btn_proj_strip = Rect::from_xywh(762, 206, 122, 26);
    let btn_refresh_files = Rect::from_xywh(826, 244, 58, 22);
    let file_list_rect = Rect::from_xywh(634, 270, 250, 254);
    let mut file_rows = [Rect::from_xywh(0, 0, 1, 1); FILES_VISIBLE];
    for i in 0..FILES_VISIBLE {
        file_rows[i] = Rect::from_xywh(640, 276 + (i as i32) * 40, 238, 36);
    }

    let status_bar = Rect::from_xywh(8, 572, 884, 22);

    Layout {
        app_control,
        toolbar,
        btn_new,
        btn_save,
        btn_load,
        btn_demo,
        btn_exp_gif,
        btn_exp_png,
        btn_exp_strip,
        btn_undo,
        btn_redo,
        btn_start,
        btn_prev,
        btn_play,
        btn_next,
        btn_fps,
        info_pill,
        strip_bar,
        add_layer_btns,
        btn_layer_dup,
        btn_layer_up,
        btn_layer_down,
        btn_layer_mute,
        btn_layer_solo,
        btn_layer_del,
        btn_key_add,
        btn_key_del,
        btn_easing,
        viewport,
        comp_display,
        timeline_panel,
        timeline_ruler,
        timeline_rows,
        timeline_lanes,
        sidebar,
        tab_transform,
        tab_vfx,
        tab_project,
        filename_box,
        btn_blend,
        prop_rows,
        key_info_box,
        layer_vfx_btns,
        color_swatches,
        btn_vfx_reset,
        btn_vfx_preset,
        vfx_rows,
        btn_proj_save,
        btn_proj_load,
        btn_proj_gif,
        btn_proj_png,
        btn_proj_strip,
        btn_refresh_files,
        file_list_rect,
        file_rows,
        status_bar,
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    // Row 1
    if l.btn_new.contains_point(x, y) { return Some(Hit::NewComp); }
    if l.btn_save.contains_point(x, y) { return Some(Hit::SaveEcomp); }
    if l.btn_load.contains_point(x, y) { return Some(Hit::LoadEcomp); }
    if l.btn_demo.contains_point(x, y) { return Some(Hit::ResetDemo); }
    if l.btn_exp_gif.contains_point(x, y) { return Some(Hit::ExportGif); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_exp_strip.contains_point(x, y) { return Some(Hit::ExportStrip); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_start.contains_point(x, y) { return Some(Hit::TransportStart); }
    if l.btn_prev.contains_point(x, y) { return Some(Hit::TransportPrev); }
    if l.btn_play.contains_point(x, y) { return Some(Hit::TransportPlay); }
    if l.btn_next.contains_point(x, y) { return Some(Hit::TransportNext); }
    if l.btn_fps.contains_point(x, y) { return Some(Hit::CycleFps); }

    // Row 2
    for &(kind, rect) in &l.add_layer_btns {
        if rect.contains_point(x, y) {
            return Some(Hit::AddLayer(kind));
        }
    }
    if l.btn_layer_dup.contains_point(x, y) { return Some(Hit::LayerDup); }
    if l.btn_layer_up.contains_point(x, y) { return Some(Hit::LayerUp); }
    if l.btn_layer_down.contains_point(x, y) { return Some(Hit::LayerDown); }
    if l.btn_layer_mute.contains_point(x, y) { return Some(Hit::LayerMute); }
    if l.btn_layer_solo.contains_point(x, y) { return Some(Hit::LayerSolo); }
    if l.btn_layer_del.contains_point(x, y) { return Some(Hit::LayerDel); }
    if l.btn_key_add.contains_point(x, y) { return Some(Hit::KeyAdd); }
    if l.btn_key_del.contains_point(x, y) { return Some(Hit::KeyDel); }
    if l.btn_easing.contains_point(x, y) { return Some(Hit::CycleEasing); }

    // Viewport & Timeline
    if l.viewport.contains_point(x, y) { return Some(Hit::Viewport); }
    if l.timeline_ruler.contains_point(x, y) { return Some(Hit::TimelineRuler); }
    for (slot, &r) in l.timeline_rows.iter().enumerate() {
        if r.contains_point(x, y) && state.layer_index_for_slot(slot).is_some() {
            return Some(Hit::TimelineRow(slot));
        }
    }

    // Sidebar Tabs & Filename
    if l.tab_transform.contains_point(x, y) { return Some(Hit::TabTransform); }
    if l.tab_vfx.contains_point(x, y) { return Some(Hit::TabVfx); }
    if l.tab_project.contains_point(x, y) { return Some(Hit::TabProject); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    match state.inspector_tab {
        InspectorTab::Transform => {
            if l.btn_blend.contains_point(x, y) { return Some(Hit::BlendCycle); }
            for &(field, _, dec_r, inc_r) in &l.prop_rows {
                if dec_r.contains_point(x, y) { return Some(Hit::PropDec(field)); }
                if inc_r.contains_point(x, y) { return Some(Hit::PropInc(field)); }
            }
            for &(lv, rect) in &l.layer_vfx_btns {
                if rect.contains_point(x, y) { return Some(Hit::LayerVfxToggle(lv)); }
            }
            for (i, &rect) in l.color_swatches.iter().enumerate() {
                if rect.contains_point(x, y) { return Some(Hit::LayerColor(i)); }
            }
        }
        InspectorTab::VfxStack => {
            if l.btn_vfx_reset.contains_point(x, y) { return Some(Hit::VfxReset); }
            if l.btn_vfx_preset.contains_point(x, y) { return Some(Hit::VfxPreset); }
            for &(kind, _, tog_r, dec_r, inc_r) in &l.vfx_rows {
                if tog_r.contains_point(x, y) { return Some(Hit::VfxToggle(kind)); }
                if dec_r.contains_point(x, y) { return Some(Hit::VfxDec(kind)); }
                if inc_r.contains_point(x, y) { return Some(Hit::VfxInc(kind)); }
            }
        }
        InspectorTab::Project => {
            if l.btn_proj_save.contains_point(x, y) { return Some(Hit::SaveEcomp); }
            if l.btn_proj_load.contains_point(x, y) { return Some(Hit::LoadEcomp); }
            if l.btn_proj_gif.contains_point(x, y) { return Some(Hit::ExportGif); }
            if l.btn_proj_png.contains_point(x, y) { return Some(Hit::ExportPng); }
            if l.btn_proj_strip.contains_point(x, y) { return Some(Hit::ExportStrip); }
            if l.btn_refresh_files.contains_point(x, y) { return Some(Hit::RefreshFiles); }
            for (slot, &r) in l.file_rows.iter().enumerate() {
                if r.contains_point(x, y) && state.file_scroll + slot < state.home_files.len() {
                    return Some(Hit::FileRow(slot));
                }
            }
        }
    }

    None
}

/// Complete studio application state (heap-allocated frame buffers & composition).
pub struct AppState {
    pub comp: Composition,
    pub preview: RgbaImage,
    pub playing: bool,
    pub inspector_tab: InspectorTab,
    pub focus: FocusArea,
    pub layer_scroll: usize,
    pub file_scroll: usize,
    pub filename: String,
    pub home_files: Vec<HomeFileEntry>,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let comp = Composition::new_showcase();
        let preview = comp.render_frame(comp.playhead);
        let mut sem_log = SemanticLogger::new("effectstudio");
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
            "effectstudio",
            &format!("{}x{} {}f @ {}fps", comp.width, comp.height, comp.frames, comp.fps),
        );
        Self {
            comp,
            preview,
            playing: false,
            inspector_tab: InspectorTab::Transform,
            focus: FocusArea::Canvas,
            layer_scroll: 0,
            file_scroll: 0,
            filename: String::from("motion_comp.ecomp"),
            home_files: Vec::new(),
            status: String::from("Ready — 4-layer Cosmic Showcase (240x135 @ 12 FPS, 48 frames)"),
            sem_log,
        }
    }

    pub fn re_render(&mut self) {
        self.preview = self.comp.render_frame(self.comp.playhead);
    }

    pub fn ensure_active_layer_visible(&mut self) {
        let n = self.comp.layers.len();
        if n == 0 {
            self.layer_scroll = 0;
            return;
        }
        // Display top-most layer at slot 0 (reverse stack order like After Effects)
        let visual_idx = (n - 1).saturating_sub(self.comp.active_layer);
        if visual_idx < self.layer_scroll {
            self.layer_scroll = visual_idx;
        } else if visual_idx >= self.layer_scroll + TIMELINE_VISIBLE {
            self.layer_scroll = visual_idx + 1 - TIMELINE_VISIBLE;
        }
        let max_s = n.saturating_sub(TIMELINE_VISIBLE);
        if self.layer_scroll > max_s {
            self.layer_scroll = max_s;
        }
    }

    pub fn layer_index_for_slot(&self, slot: usize) -> Option<usize> {
        let n = self.comp.layers.len();
        let visual = self.layer_scroll + slot;
        if visual < n {
            Some(n - 1 - visual)
        } else {
            None
        }
    }

    pub fn seek(&mut self, frame: u16) {
        let clamped = frame.min(self.comp.frames.saturating_sub(1));
        if clamped != self.comp.playhead {
            self.comp.playhead = clamped;
            self.re_render();
        }
    }

    pub fn step_frame(&mut self, delta: i32) {
        let total = self.comp.frames.max(1) as i32;
        let next = (self.comp.playhead as i32 + delta).rem_euclid(total) as u16;
        self.comp.playhead = next;
        self.re_render();
    }

    pub fn x_to_frame(&self, x: i32, lane: Rect) -> u16 {
        let w = lane.width().max(1);
        let rel = (x - lane.left).clamp(0, w - 1);
        let last = self.comp.frames.saturating_sub(1) as i32;
        ((rel * last + w / 2) / w).clamp(0, last) as u16
    }

    pub fn frame_to_x(&self, frame: u16, lane: Rect) -> i32 {
        let last = self.comp.frames.saturating_sub(1).max(1) as i32;
        let usable = (lane.width() - 12).max(1);
        lane.left + 6 + ((frame as i32) * usable) / last
    }

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.status = if self.playing {
            format!("Playing @ {} FPS (Space to pause)", self.comp.fps)
        } else {
            format!("Paused at F{:02}/{}", self.comp.playhead + 1, self.comp.frames)
        };
    }

    pub fn new_blank_comp(&mut self) {
        self.playing = false;
        self.comp = Composition::new_blank();
        self.layer_scroll = 0;
        self.re_render();
        self.status = String::from("Created new blank composition (240x135, 48 frames)");
    }

    pub fn reset_showcase(&mut self) {
        self.playing = false;
        self.comp = Composition::new_showcase();
        self.ensure_active_layer_visible();
        self.re_render();
        self.status = String::from("Loaded 4-layer Cosmic Showcase composition");
    }

    pub fn select_layer(&mut self, idx: usize) {
        if idx < self.comp.layers.len() {
            self.comp.active_layer = idx;
            self.ensure_active_layer_visible();
            self.status = format!("Selected layer '{}'", self.comp.active().name);
        }
    }

    pub fn step_property(&mut self, field: PropField, dir: i16) {
        let (dx, dy, ds, dr, dop) = match field {
            PropField::PosX => (dir * 8, 0, 0, 0, 0),
            PropField::PosY => (0, dir * 8, 0, 0, 0),
            PropField::Scale => (0, 0, dir * 10, 0, 0),
            PropField::Rotation => (0, 0, 0, dir * 15, 0),
            PropField::Opacity => (0, 0, 0, 0, dir * 10),
        };
        self.comp.nudge_property(dx, dy, ds, dr, dop, true);
        self.re_render();
        let xf = self.comp.active().evaluate(self.comp.playhead);
        self.status = format!(
            "{} @ F{:02}: X={} Y={} S={}% R={}deg O={}%",
            self.comp.active().name,
            self.comp.playhead + 1,
            xf.pos_x,
            xf.pos_y,
            xf.scale,
            xf.rotation,
            xf.opacity
        );
    }

    pub fn toggle_layer_vfx(&mut self, kind: LayerVfxKind) {
        self.comp.push_undo();
        let vfx = &mut self.comp.active_mut().vfx;
        let state = match kind {
            LayerVfxKind::Bloom => { vfx.bloom = !vfx.bloom; vfx.bloom }
            LayerVfxKind::Chromatic => { vfx.chromatic = !vfx.chromatic; vfx.chromatic }
            LayerVfxKind::Blur => { vfx.blur = !vfx.blur; vfx.blur }
            LayerVfxKind::Wave => { vfx.wave = !vfx.wave; vfx.wave }
        };
        self.re_render();
        self.status = format!(
            "{}: {}",
            kind.label(),
            if state { "ON" } else { "OFF" }
        );
    }

    pub fn set_layer_palette(&mut self, idx: usize) {
        if let Some(&(c, a)) = LAYER_PALETTE.get(idx) {
            self.comp.push_undo();
            let l = self.comp.active_mut();
            l.color = c;
            l.accent = a;
            self.re_render();
            self.status = format!("Applied palette #{} to '{}'", idx + 1, self.comp.active().name);
        }
    }

    pub fn toggle_vfx(&mut self, kind: VfxKind) {
        self.comp.push_undo();
        let slot = self.comp.vfx.slot_mut(kind);
        slot.enabled = !slot.enabled;
        let on = slot.enabled;
        let inten = slot.intensity;
        self.re_render();
        self.status = format!(
            "VFX {}: {} ({}%)",
            kind.label(),
            if on { "ON" } else { "OFF" },
            inten
        );
    }

    pub fn step_vfx_intensity(&mut self, kind: VfxKind, delta: i16) {
        self.comp.push_undo();
        let slot = self.comp.vfx.slot_mut(kind);
        slot.intensity = (slot.intensity as i16 + delta).clamp(0, 100) as u8;
        if slot.intensity > 0 && delta > 0 {
            slot.enabled = true;
        }
        let inten = slot.intensity;
        self.re_render();
        self.status = format!("VFX {} intensity -> {}%", kind.label(), inten);
    }

    pub fn reset_vfx(&mut self) {
        self.comp.push_undo();
        self.comp.vfx = VfxStack::all_off();
        self.re_render();
        self.status = String::from("All master VFX filters reset to OFF");
    }

    pub fn apply_vfx_preset(&mut self) {
        self.comp.push_undo();
        self.comp.vfx = VfxStack::cyber_crt_preset();
        self.re_render();
        self.status = String::from("Applied Cyber CRT VFX stack preset");
    }

    pub fn undo(&mut self) -> bool {
        if self.comp.undo() {
            self.ensure_active_layer_visible();
            self.re_render();
            self.status = format!("Undo (remaining: {})", self.comp.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.comp.redo() {
            self.ensure_active_layer_visible();
            self.re_render();
            self.status = format!("Redo (remaining: {})", self.comp.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    // ------------------------------------------------------------------------
    // Filename & File I/O Helpers
    // ------------------------------------------------------------------------

    pub fn set_filename(&mut self, raw: &str) {
        let mut clean = String::new();
        for ch in raw.trim().chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.') {
                clean.push(ch);
            }
            if clean.len() >= 36 {
                break;
            }
        }
        if !clean.is_empty() {
            self.filename = clean;
        }
    }

    pub fn push_filename_char(&mut self, ch: char) {
        if self.filename.len() < 36
            && (ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.'))
        {
            self.filename.push(ch);
        }
    }

    pub fn pop_filename_char(&mut self) {
        self.filename.pop();
    }

    pub fn file_stem(&self) -> String {
        let raw = self.filename.trim();
        let base = raw.rsplit('/').next().unwrap_or(raw);
        let stem = if let Some(pos) = base.rfind('.') {
            &base[..pos]
        } else {
            base
        };
        if stem.is_empty() {
            String::from("motion_comp")
        } else {
            String::from(stem)
        }
    }

    pub fn build_animated_gif_bytes(&self) -> Vec<u8> {
        let total = self.comp.frames.max(1);
        let delay_cs = ((100u16 + (self.comp.fps as u16) / 2) / (self.comp.fps.max(1) as u16)).max(4);
        let mut rendered: Vec<RgbaImage> = Vec::with_capacity(total as usize);
        for f in 0..total {
            rendered.push(self.comp.render_frame(f));
        }
        let refs: Vec<(&RgbaImage, u16)> = rendered.iter().map(|img| (img, delay_cs)).collect();
        encode_animated_gif(&refs, true)
    }

    pub fn build_frame_png_bytes(&self) -> Vec<u8> {
        encode_png(&self.preview)
    }

    pub fn build_strip_png_bytes(&self) -> Vec<u8> {
        let strip = self.comp.render_sprite_strip(STRIP_FRAMES);
        encode_png(&strip)
    }

    pub fn save_ecomp(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}.ecomp", self.file_stem());
        let json = write_ecomp(&self.comp);
        match fs.write_file(&path, json.as_bytes()) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.status = format!("Saved {} ({} B)", path, json.len());
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "ecomp.save",
                    &path,
                    &format!("{}B {} layers", json.len(), self.comp.layers.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "ecomp.save", &path, &e);
                Err(e)
            }
        }
    }

    pub fn load_ecomp_path(&mut self, path: &str, fs: &impl FsBackend) -> Result<(), String> {
        let raw = match fs.read_file(path, 2 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "ecomp.load", path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let err = String::from("Invalid UTF-8 .ecomp");
                self.sem_log.log_error(now_ms(), 0, "ecomp.load", path, &err);
                return Err(err);
            }
        };
        let loaded = match read_ecomp(text) {
            Ok(c) => c,
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "ecomp.load", path, &e);
                return Err(e);
            }
        };
        self.playing = false;
        self.comp = loaded;
        self.ensure_active_layer_visible();
        self.re_render();
        if let Some(name) = path.rsplit('/').next() {
            self.set_filename(name);
        }
        self.status = format!(
            "Loaded {} ({} layers, {}f @ {} FPS)",
            path,
            self.comp.layers.len(),
            self.comp.frames,
            self.comp.fps
        );
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "ecomp.load",
            path,
            &format!("{} layers {}f", self.comp.layers.len(), self.comp.frames),
        );
        Ok(())
    }

    pub fn load_current_ecomp(&mut self, fs: &impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}.ecomp", self.file_stem());
        self.load_ecomp_path(&path, fs)?;
        Ok(path)
    }

    pub fn export_gif(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}.gif", self.file_stem());
        let bytes = self.build_animated_gif_bytes();
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.status = format!(
                    "Exported GIF89a {} ({}f, {} KiB)",
                    path,
                    self.comp.frames,
                    (bytes.len() + 512) / 1024
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.gif",
                    &path,
                    &format!("{}B {}f", bytes.len(), self.comp.frames),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.gif", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_png(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}.png", self.file_stem());
        let bytes = self.build_frame_png_bytes();
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.status = format!(
                    "Exported PNG {} (F{:02}, {} KiB)",
                    path,
                    self.comp.playhead + 1,
                    (bytes.len() + 512) / 1024
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.png",
                    &path,
                    &format!("{}B F{:02}", bytes.len(), self.comp.playhead + 1),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.png", &path, &e);
                Err(e)
            }
        }
    }

    pub fn export_strip(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = format!("/home/{}_strip.png", self.file_stem());
        let bytes = self.build_strip_png_bytes();
        match fs.write_file(&path, &bytes) {
            Ok(()) => {
                self.refresh_home_files(fs);
                self.status = format!(
                    "Exported PNG Strip {} ({}f, {} KiB)",
                    path,
                    STRIP_FRAMES,
                    (bytes.len() + 512) / 1024
                );
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "export.strip",
                    &path,
                    &format!("{}B {}f", bytes.len(), STRIP_FRAMES),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(now_ms(), 0, "export.strip", &path, &e);
                Err(e)
            }
        }
    }

    pub fn refresh_home_files(&mut self, fs: &impl FsBackend) {
        self.home_files.clear();
        if let Ok(entries) = fs.list_dir("/home") {
            for ent in entries {
                if ent.is_dir {
                    continue;
                }
                let lower = ent.name.to_ascii_lowercase();
                let badge = if lower.ends_with(".ecomp") {
                    "ECOMP"
                } else if lower.ends_with(".gif") {
                    "GIF"
                } else if lower.ends_with(".png") {
                    "PNG"
                } else {
                    continue;
                };
                self.home_files.push(HomeFileEntry {
                    path: format!("/home/{}", ent.name),
                    name: ent.name,
                    size: ent.size,
                    badge,
                });
            }
            self.home_files.sort_by(|a, b| a.name.cmp(&b.name));
        }
        let max_s = self.home_files.len().saturating_sub(FILES_VISIBLE);
        if self.file_scroll > max_s {
            self.file_scroll = max_s;
        }
    }

    /// Execute headless semantic canvas commands (`frame N`, `pos X,Y`, `scale S`, `rot R`,
    /// `opacity O`, `title TEXT`).
    pub fn execute_canvas_command(&mut self, cmd: &str) -> bool {
        let trimmed = cmd.trim();
        let (verb, rest) = match trimmed.find(' ') {
            Some(i) => (&trimmed[..i], trimmed[i + 1..].trim()),
            None => (trimmed, ""),
        };
        match verb {
            "frame" => {
                if let Ok(f) = rest.parse::<u16>() {
                    self.seek(f);
                    self.status = format!("Seeked playhead to frame {}", self.comp.playhead);
                    return true;
                }
                false
            }
            "pos" => {
                let mut parts = rest.split(',');
                if let (Some(xs), Some(ys)) = (parts.next(), parts.next()) {
                    if let (Ok(nx), Ok(ny)) = (xs.trim().parse::<i16>(), ys.trim().parse::<i16>()) {
                        let cur = self.comp.active().evaluate(self.comp.playhead);
                        self.comp.nudge_property(nx - cur.pos_x, ny - cur.pos_y, 0, 0, 0, true);
                        self.re_render();
                        self.status = format!("Moved '{}' to ({},{})", self.comp.active().name, nx, ny);
                        return true;
                    }
                }
                false
            }
            "scale" => {
                if let Ok(s) = rest.parse::<i16>() {
                    let cur = self.comp.active().evaluate(self.comp.playhead);
                    self.comp.nudge_property(0, 0, s - cur.scale, 0, 0, true);
                    self.re_render();
                    self.status = format!("Scaled '{}' to {}%", self.comp.active().name, s.clamp(20, 250));
                    return true;
                }
                false
            }
            "rot" => {
                if let Ok(r) = rest.parse::<i16>() {
                    let cur = self.comp.active().evaluate(self.comp.playhead);
                    self.comp.nudge_property(0, 0, 0, r - cur.rotation, 0, true);
                    self.re_render();
                    self.status = format!("Rotated '{}' to {}deg", self.comp.active().name, r);
                    return true;
                }
                false
            }
            "opacity" => {
                if let Ok(o) = rest.parse::<i16>() {
                    let cur = self.comp.active().evaluate(self.comp.playhead);
                    self.comp.nudge_property(0, 0, 0, 0, o - cur.opacity as i16, true);
                    self.re_render();
                    self.status = format!("Set '{}' opacity to {}%", self.comp.active().name, o.clamp(0, 100));
                    return true;
                }
                false
            }
            "title" => {
                if !rest.is_empty() {
                    self.comp.push_undo();
                    self.comp.active_mut().text = String::from(rest);
                    self.re_render();
                    self.status = format!("Updated layer text to '{}'", rest);
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}
