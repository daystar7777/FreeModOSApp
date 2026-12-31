//! Pure-Rust layout geometry, hit-testing, state management, and `FsBackend` file I/O
//! for SolidStudio Pro. Compiles identically on host (`cargo test`) and FreeModOS (`no_std`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::{encode_png, FsBackend};

use crate::formats::{read_obj, read_stl, write_obj, write_stl_ascii, write_stl_binary};
use crate::math3d::abs_f32;
use crate::model::{
    CadScene, MassProperties, ParamField, PartMesh, PrimitiveKind, MATERIALS,
};
use crate::render3d::{CameraPreset, OrbitCamera, ShadingMode, ViewportRenderer, VIEWPORT_H, VIEWPORT_W};

pub const WIN_X: i32 = 56;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const PARTS_VISIBLE: usize = 8;
pub const FILES_VISIBLE: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Parameters,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Viewport,
    Filename,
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
    // Row 1: Action & Export/Import Toolbar
    NewScene,
    ResetDemo,
    Undo,
    Redo,
    ExportBinStl,
    ExportAsciiStl,
    ExportObj,
    ExportPng,
    ImportStl,
    ImportObj,
    // Row 2: Add Primitives, Camera Views, Shading Modes
    AddPrimitive(PrimitiveKind),
    CamPreset(CameraPreset),
    ZoomOut,
    ZoomIn,
    OrbitLeft,
    OrbitRight,
    OrbitUp,
    ShadeMode(ShadingMode),
    // Left Feature Tree
    PartEye(usize),
    PartRow(usize),
    PartDup,
    PartMirrorX,
    PartArray,
    PartVisToggle,
    PartMatCycle,
    PartDelete,
    // Center 3D Viewport
    Viewport,
    // Right Inspector Tabs & Persistent Filename
    TabParams,
    TabFiles,
    FilenameBox,
    // Parameters Tab
    ParamDec(ParamField),
    ParamInc(ParamField),
    MaterialSwatch(usize),
    // Files Tab
    ScanFiles,
    FileRow(usize),
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub app_control: Rect,
    // Row 1: Action & I/O Toolbar
    pub toolbar: Rect,
    pub btn_new: Rect,
    pub btn_demo: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub btn_exp_bin_stl: Rect,
    pub btn_exp_asc_stl: Rect,
    pub btn_exp_obj: Rect,
    pub btn_exp_png: Rect,
    pub btn_imp_stl: Rect,
    pub btn_imp_obj: Rect,
    pub info_pill: Rect,

    // Row 2: Primitives, Camera, Shading Strip
    pub mode_bar: Rect,
    pub prim_btns: [(PrimitiveKind, Rect); 7],
    pub btn_cam_iso: Rect,
    pub btn_cam_front: Rect,
    pub btn_cam_top: Rect,
    pub btn_cam_right: Rect,
    pub btn_cam_reset: Rect,
    pub btn_zoom_out: Rect,
    pub btn_zoom_in: Rect,
    pub btn_orbit_left: Rect,
    pub btn_orbit_right: Rect,
    pub btn_orbit_up: Rect,
    pub shade_btns: [(ShadingMode, Rect); 4],

    // Left Feature Tree & Mass Properties Panel
    pub tree_panel: Rect,
    pub part_list_rect: Rect,
    pub part_rows: [Rect; PARTS_VISIBLE],
    pub part_eyes: [Rect; PARTS_VISIBLE],
    pub btn_dup: Rect,
    pub btn_mirror_x: Rect,
    pub btn_array: Rect,
    pub btn_vis: Rect,
    pub btn_mat_cycle: Rect,
    pub btn_delete: Rect,
    pub mass_card: Rect,

    // Center 3D Viewport
    pub viewport: Rect,
    pub viewport_inner: Rect,

    // Right Inspector Sidebar
    pub sidebar: Rect,
    pub tab_params: Rect,
    pub tab_files: Rect,
    pub filename_box: Rect,

    // Parameters Tab
    pub part_header: Rect,
    pub param_rows: [(ParamField, Rect, Rect, Rect); 9], // (field, row, minus, plus)
    pub mat_swatches: [Rect; 8],

    // Files Tab
    pub btn_scan_files: Rect,
    pub file_list_rect: Rect,
    pub file_rows: [Rect; FILES_VISIBLE],

    // Bottom Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let app_control = Rect::from_xywh(0, 0, WIN_W, 32);
    // Row 1: Main Toolbar (y = 36..68, x = 8..892)
    let toolbar = Rect::new(8, 36, 892, 68);
    let y1 = 40;
    let h1 = 24;
    let btn_new = Rect::from_xywh(12, y1, 40, h1);
    let btn_demo = Rect::from_xywh(55, y1, 46, h1);
    let btn_undo = Rect::from_xywh(105, y1, 44, h1);
    let btn_redo = Rect::from_xywh(152, y1, 44, h1);
    let btn_exp_bin_stl = Rect::from_xywh(202, y1, 60, h1);
    let btn_exp_asc_stl = Rect::from_xywh(265, y1, 60, h1);
    let btn_exp_obj = Rect::from_xywh(328, y1, 58, h1);
    let btn_exp_png = Rect::from_xywh(389, y1, 58, h1);
    let btn_imp_stl = Rect::from_xywh(453, y1, 58, h1);
    let btn_imp_obj = Rect::from_xywh(514, y1, 58, h1);
    let info_pill = Rect::new(578, y1, 888, y1 + h1);

    // Row 2: Primitives, Camera & Shading Strip (y = 72..100, x = 8..892)
    let mode_bar = Rect::new(8, 72, 892, 100);
    let y2 = 75;
    let h2 = 22;
    let prim_specs: [(PrimitiveKind, i32, i32); 7] = [
        (PrimitiveKind::Box, 11, 39),
        (PrimitiveKind::Cylinder, 52, 37),
        (PrimitiveKind::Sphere, 91, 39),
        (PrimitiveKind::Cone, 132, 45),
        (PrimitiveKind::Torus, 179, 53),
        (PrimitiveKind::HexPrism, 234, 40),
        (PrimitiveKind::Tube, 276, 47),
    ];
    let mut prim_btns = [(PrimitiveKind::Box, Rect::EMPTY); 7];
    for (i, &(kind, x, w)) in prim_specs.iter().enumerate() {
        prim_btns[i] = (kind, Rect::from_xywh(x, y2, w, h2));
    }

    let btn_cam_iso = Rect::from_xywh(327, y2, 30, h2);
    let btn_cam_front = Rect::from_xywh(359, y2, 43, h2);
    let btn_cam_top = Rect::from_xywh(404, y2, 33, h2);
    let btn_cam_right = Rect::from_xywh(439, y2, 45, h2);
    let btn_cam_reset = Rect::from_xywh(486, y2, 47, h2);
    let btn_zoom_out = Rect::from_xywh(536, y2, 25, h2);
    let btn_zoom_in = Rect::from_xywh(563, y2, 25, h2);
    let btn_orbit_left = Rect::from_xywh(591, y2, 42, h2);
    let btn_orbit_right = Rect::from_xywh(635, y2, 42, h2);
    let btn_orbit_up = Rect::from_xywh(679, y2, 42, h2);

    let shade_btns = [
        (ShadingMode::ShadedEdges, Rect::from_xywh(725, y2, 39, h2)),
        (ShadingMode::SolidPhong, Rect::from_xywh(766, y2, 41, h2)),
        (ShadingMode::Wireframe, Rect::from_xywh(809, y2, 39, h2)),
        (ShadingMode::XRay, Rect::from_xywh(850, y2, 39, h2)),
    ];

    // Left Feature Tree Panel (x = 8..184, y = 104..566)
    let tree_panel = Rect::new(8, 104, 184, 566);
    let part_list_rect = Rect::new(12, 126, 180, 388);
    let mut part_rows = [Rect::EMPTY; PARTS_VISIBLE];
    let mut part_eyes = [Rect::EMPTY; PARTS_VISIBLE];
    for i in 0..PARTS_VISIBLE {
        let ry = 128 + (i as i32) * 32;
        part_rows[i] = Rect::from_xywh(14, ry, 164, 30);
        part_eyes[i] = Rect::from_xywh(17, ry + 4, 22, 22);
    }
    let btn_dup = Rect::from_xywh(12, 394, 53, 24);
    let btn_mirror_x = Rect::from_xywh(68, 394, 54, 24);
    let btn_array = Rect::from_xywh(125, 394, 55, 24);
    let btn_vis = Rect::from_xywh(12, 422, 53, 24);
    let btn_mat_cycle = Rect::from_xywh(68, 422, 54, 24);
    let btn_delete = Rect::from_xywh(125, 422, 55, 24);
    let mass_card = Rect::new(12, 452, 180, 560);

    // Center 3D Viewport (x = 190..666, y = 104..566; inner = 472 x 458)
    let viewport = Rect::new(190, 104, 666, 566);
    let viewport_inner = Rect::from_xywh(192, 106, VIEWPORT_W as i32, VIEWPORT_H as i32);

    // Right Inspector Sidebar (x = 672..892, y = 104..566)
    let sidebar = Rect::new(672, 104, 892, 566);
    let tab_params = Rect::from_xywh(676, 108, 104, 26);
    let tab_files = Rect::from_xywh(784, 108, 104, 26);
    let filename_box = Rect::from_xywh(710, 534, 178, 26);

    // Parameters Tab Controls
    let part_header = Rect::new(676, 138, 888, 162);
    let mut param_rows = [(ParamField::DimA, Rect::EMPTY, Rect::EMPTY, Rect::EMPTY); 9];
    for (i, &field) in ParamField::ALL.iter().enumerate() {
        let ry = 166 + (i as i32) * 25;
        let row = Rect::from_xywh(676, ry, 212, 22);
        let minus = Rect::from_xywh(826, ry + 1, 28, 20);
        let plus = Rect::from_xywh(857, ry + 1, 28, 20);
        param_rows[i] = (field, row, minus, plus);
    }

    // Crisp 2x4 MATERIAL grid (104px wide buttons, full unclipped names above filename_box at y=534)
    let mut mat_swatches = [Rect::EMPTY; 8];
    for i in 0..8 {
        let col = (i % 2) as i32;
        let row = (i / 2) as i32;
        mat_swatches[i] = Rect::from_xywh(676 + col * 108, 412 + row * 29, 104, 25);
    }

    // Files Tab Controls
    let btn_scan_files = Rect::from_xywh(818, 140, 70, 24);
    let file_list_rect = Rect::new(676, 172, 888, 520);
    let mut file_rows = [Rect::EMPTY; FILES_VISIBLE];
    for i in 0..FILES_VISIBLE {
        file_rows[i] = Rect::from_xywh(678, 176 + (i as i32) * 42, 208, 38);
    }

    // Bottom Status Bar (y = 570..594)
    let status_bar = Rect::new(8, 570, 892, 594);

    Layout {
        app_control,
        toolbar,
        btn_new,
        btn_demo,
        btn_undo,
        btn_redo,
        btn_exp_bin_stl,
        btn_exp_asc_stl,
        btn_exp_obj,
        btn_exp_png,
        btn_imp_stl,
        btn_imp_obj,
        info_pill,
        mode_bar,
        prim_btns,
        btn_cam_iso,
        btn_cam_front,
        btn_cam_top,
        btn_cam_right,
        btn_cam_reset,
        btn_zoom_out,
        btn_zoom_in,
        btn_orbit_left,
        btn_orbit_right,
        btn_orbit_up,
        shade_btns,
        tree_panel,
        part_list_rect,
        part_rows,
        part_eyes,
        btn_dup,
        btn_mirror_x,
        btn_array,
        btn_vis,
        btn_mat_cycle,
        btn_delete,
        mass_card,
        viewport,
        viewport_inner,
        sidebar,
        tab_params,
        tab_files,
        filename_box,
        part_header,
        param_rows,
        mat_swatches,
        btn_scan_files,
        file_list_rect,
        file_rows,
        status_bar,
    }
}

pub fn hit_test(l: &Layout, state: &AppState, x: i32, y: i32) -> Option<Hit> {
    if l.btn_new.contains_point(x, y) { return Some(Hit::NewScene); }
    if l.btn_demo.contains_point(x, y) { return Some(Hit::ResetDemo); }
    if l.btn_undo.contains_point(x, y) { return Some(Hit::Undo); }
    if l.btn_redo.contains_point(x, y) { return Some(Hit::Redo); }
    if l.btn_exp_bin_stl.contains_point(x, y) { return Some(Hit::ExportBinStl); }
    if l.btn_exp_asc_stl.contains_point(x, y) { return Some(Hit::ExportAsciiStl); }
    if l.btn_exp_obj.contains_point(x, y) { return Some(Hit::ExportObj); }
    if l.btn_exp_png.contains_point(x, y) { return Some(Hit::ExportPng); }
    if l.btn_imp_stl.contains_point(x, y) { return Some(Hit::ImportStl); }
    if l.btn_imp_obj.contains_point(x, y) { return Some(Hit::ImportObj); }

    for &(kind, r) in &l.prim_btns {
        if r.contains_point(x, y) { return Some(Hit::AddPrimitive(kind)); }
    }
    if l.btn_cam_iso.contains_point(x, y) { return Some(Hit::CamPreset(CameraPreset::Iso)); }
    if l.btn_cam_front.contains_point(x, y) { return Some(Hit::CamPreset(CameraPreset::Front)); }
    if l.btn_cam_top.contains_point(x, y) { return Some(Hit::CamPreset(CameraPreset::Top)); }
    if l.btn_cam_right.contains_point(x, y) { return Some(Hit::CamPreset(CameraPreset::Right)); }
    if l.btn_cam_reset.contains_point(x, y) { return Some(Hit::CamPreset(CameraPreset::Reset)); }
    if l.btn_zoom_out.contains_point(x, y) { return Some(Hit::ZoomOut); }
    if l.btn_zoom_in.contains_point(x, y) { return Some(Hit::ZoomIn); }
    if l.btn_orbit_left.contains_point(x, y) { return Some(Hit::OrbitLeft); }
    if l.btn_orbit_right.contains_point(x, y) { return Some(Hit::OrbitRight); }
    if l.btn_orbit_up.contains_point(x, y) { return Some(Hit::OrbitUp); }

    for &(mode, r) in &l.shade_btns {
        if r.contains_point(x, y) { return Some(Hit::ShadeMode(mode)); }
    }

    for slot in 0..PARTS_VISIBLE {
        if state.part_index_for_slot(slot).is_some() {
            if l.part_eyes[slot].contains_point(x, y) {
                return Some(Hit::PartEye(slot));
            }
            if l.part_rows[slot].contains_point(x, y) {
                return Some(Hit::PartRow(slot));
            }
        }
    }
    if l.btn_dup.contains_point(x, y) { return Some(Hit::PartDup); }
    if l.btn_mirror_x.contains_point(x, y) { return Some(Hit::PartMirrorX); }
    if l.btn_array.contains_point(x, y) { return Some(Hit::PartArray); }
    if l.btn_vis.contains_point(x, y) { return Some(Hit::PartVisToggle); }
    if l.btn_mat_cycle.contains_point(x, y) { return Some(Hit::PartMatCycle); }
    if l.btn_delete.contains_point(x, y) { return Some(Hit::PartDelete); }

    if l.viewport.contains_point(x, y) {
        return Some(Hit::Viewport);
    }

    if l.tab_params.contains_point(x, y) { return Some(Hit::TabParams); }
    if l.tab_files.contains_point(x, y) { return Some(Hit::TabFiles); }
    if l.filename_box.contains_point(x, y) { return Some(Hit::FilenameBox); }

    match state.inspector_tab {
        InspectorTab::Parameters => {
            for &(field, _, minus, plus) in &l.param_rows {
                if minus.contains_point(x, y) { return Some(Hit::ParamDec(field)); }
                if plus.contains_point(x, y) { return Some(Hit::ParamInc(field)); }
            }
            for (i, r) in l.mat_swatches.iter().enumerate() {
                if r.contains_point(x, y) { return Some(Hit::MaterialSwatch(i)); }
            }
        }
        InspectorTab::Files => {
            if l.btn_scan_files.contains_point(x, y) { return Some(Hit::ScanFiles); }
            for slot in 0..FILES_VISIBLE {
                if state.file_scroll + slot < state.home_files.len()
                    && l.file_rows[slot].contains_point(x, y)
                {
                    return Some(Hit::FileRow(slot));
                }
            }
        }
    }
    None
}

// ============================================================================
// Application State
// ============================================================================

pub struct AppState {
    pub scene: CadScene,
    pub meshes: Vec<PartMesh>,
    pub mass: MassProperties,
    pub camera: OrbitCamera,
    pub shading: ShadingMode,
    pub renderer: ViewportRenderer,
    pub inspector_tab: InspectorTab,
    pub focus: FocusArea,
    pub part_scroll: usize,
    pub file_scroll: usize,
    pub filename: String,
    pub home_files: Vec<HomeFileEntry>,
    pub status: String,
    pub sem_log: SemanticLogger,
}

impl AppState {
    pub fn new() -> Self {
        let scene = CadScene::new_flange_showcase();
        let (meshes, mass) = scene.evaluate();
        let camera = OrbitCamera::default_iso();
        let shading = ShadingMode::ShadedEdges;
        let mut renderer = ViewportRenderer::new(VIEWPORT_W, VIEWPORT_H);
        renderer.render(&meshes, &camera, shading);
        let status = format!(
            "Ready — Mechanical Flange Assembly ({} parts, {} tris)",
            mass.visible_parts, mass.triangle_count
        );
        let mut sem_log = SemanticLogger::new("solidstudio");
        sem_log.record(
            0,
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "solidstudio",
            &format!("parts={} tris={}", mass.visible_parts, mass.triangle_count),
        );
        Self {
            scene,
            meshes,
            mass,
            camera,
            shading,
            renderer,
            inspector_tab: InspectorTab::Parameters,
            focus: FocusArea::Viewport,
            part_scroll: 0,
            file_scroll: 0,
            filename: String::from("flange_gear"),
            home_files: Vec::new(),
            status,
            sem_log,
        }
    }

    pub fn rebuild_and_render(&mut self) {
        let (meshes, mass) = self.scene.evaluate();
        self.meshes = meshes;
        self.mass = mass;
        let max_scroll = self.scene.parts.len().saturating_sub(PARTS_VISIBLE);
        if self.part_scroll > max_scroll {
            self.part_scroll = max_scroll;
        }
        self.renderer.render(&self.meshes, &self.camera, self.shading);
    }

    pub fn rerender_only(&mut self) {
        self.renderer.render(&self.meshes, &self.camera, self.shading);
    }

    pub fn part_index_for_slot(&self, slot: usize) -> Option<usize> {
        let idx = self.part_scroll + slot;
        if idx < self.scene.parts.len() {
            Some(idx)
        } else {
            None
        }
    }

    pub fn ensure_selected_visible(&mut self) {
        if let Some(idx) = self.scene.selected_idx {
            if idx < self.part_scroll {
                self.part_scroll = idx;
            } else if idx >= self.part_scroll + PARTS_VISIBLE {
                self.part_scroll = idx + 1 - PARTS_VISIBLE;
            }
        }
    }

    // ------------------------------------------------------------------------
    // Modeling, Feature Tree & Camera Actions
    // ------------------------------------------------------------------------

    pub fn new_scene(&mut self) {
        self.scene = CadScene::new_blank();
        self.filename = String::from("part_model");
        self.part_scroll = 0;
        self.camera = OrbitCamera::default_iso();
        self.rebuild_and_render();
        self.status = String::from("New CAD scene created (Box 24x20x24 mm)");
    }

    pub fn reset_demo(&mut self) {
        self.scene = CadScene::new_flange_showcase();
        self.filename = String::from("flange_gear");
        self.part_scroll = 0;
        self.camera = OrbitCamera::default_iso();
        self.rebuild_and_render();
        self.status = format!(
            "Loaded Mechanical Flange Assembly ({} parts, {} tris)",
            self.mass.visible_parts, self.mass.triangle_count
        );
    }

    pub fn add_primitive(&mut self, kind: PrimitiveKind) {
        if let Some(idx) = self.scene.add_primitive(kind) {
            let nm = self.scene.parts[idx].name.clone();
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Added {} ({} tris total)", nm, self.mass.triangle_count);
        } else {
            self.status = String::from("Part limit reached (32 parts max)");
            self.sem_log
                .log_error(0, 20, "part.add", kind.label(), "part limit reached (32)");
        }
    }

    pub fn duplicate_selected(&mut self) {
        if let Some(idx) = self.scene.duplicate_selected() {
            let nm = self.scene.parts[idx].name.clone();
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Duplicated -> '{}'", nm);
        } else {
            self.status = String::from("Select a part to duplicate");
        }
    }

    pub fn mirror_selected_x(&mut self) {
        if let Some(idx) = self.scene.mirror_selected_x() {
            let nm = self.scene.parts[idx].name.clone();
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Mirrored X -> '{}'", nm);
        } else {
            self.status = String::from("Select a part to mirror");
        }
    }

    pub fn polar_array_selected(&mut self) {
        self.polar_array_selected_count(4);
    }

    pub fn polar_array_selected_count(&mut self, count: usize) -> usize {
        let added = self.scene.polar_array_selected(count);
        if added > 0 {
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Polar Array {}x: added {} parts", count.clamp(2, 8), added);
        } else {
            self.status = String::from("Unable to create polar array (no selection or limit)");
            self.sem_log
                .log_error(0, 62, "part.array", "Polar Array", "no selection or limit");
        }
        added
    }

    pub fn delete_selected(&mut self) {
        if self.scene.delete_selected() {
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Deleted part ({} remaining)", self.scene.parts.len());
        } else {
            self.status = String::from("No part selected to delete");
        }
    }

    pub fn select_part(&mut self, idx: usize) {
        if idx < self.scene.parts.len() {
            self.scene.selected_idx = Some(idx);
            self.ensure_selected_visible();
            let nm = self.scene.parts[idx].name.clone();
            let kd = self.scene.parts[idx].kind.label();
            self.rebuild_and_render();
            self.status = format!("Selected '{}' ({})", nm, kd);
        }
    }

    pub fn toggle_part_visibility(&mut self, idx: usize) {
        if let Some(vis) = self.scene.toggle_visibility(idx) {
            let nm = self.scene.parts[idx].name.clone();
            self.rebuild_and_render();
            self.status = format!("'{}' {}", nm, if vis { "shown" } else { "hidden" });
        }
    }

    pub fn toggle_selected_visibility(&mut self) {
        if let Some(idx) = self.scene.selected_idx {
            self.toggle_part_visibility(idx);
        }
    }

    pub fn cycle_selected_material(&mut self) {
        if let Some(cur) = self.scene.selected().map(|p| p.material_idx) {
            let next = (cur + 1) % MATERIALS.len();
            self.set_selected_material(next);
        }
    }

    pub fn set_selected_material(&mut self, mat_idx: usize) {
        if self.scene.set_selected_material(mat_idx) {
            self.rebuild_and_render();
            self.status = format!("Material: {}", MATERIALS[mat_idx % MATERIALS.len()].name);
        }
    }

    pub fn step_param(&mut self, field: ParamField, dir: i32) {
        if self.scene.step_selected_param(field, dir) {
            self.rebuild_and_render();
            if let Some(p) = self.scene.selected() {
                let v = p.param_value(field);
                self.status = format!("{}: {} = {}", p.name, field.short_name(), fmt_1dp(v));
            }
        }
    }

    pub fn set_param(&mut self, field: ParamField, value: f32) -> bool {
        if self.scene.set_selected_param(field, value) {
            self.rebuild_and_render();
            if let Some(p) = self.scene.selected() {
                let v = p.param_value(field);
                self.status = format!("{}: {} = {}", p.name, field.short_name(), fmt_1dp(v));
            }
            true
        } else {
            false
        }
    }

    pub fn undo(&mut self) -> bool {
        if self.scene.undo() {
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Undo (history: {})", self.scene.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.scene.redo() {
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Redo (redo left: {})", self.scene.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn set_shading(&mut self, mode: ShadingMode) {
        self.shading = mode;
        self.rerender_only();
        self.status = format!("Shading: {}", mode.label());
    }

    pub fn set_camera_preset(&mut self, preset: CameraPreset) {
        self.camera.apply_preset(preset);
        self.rerender_only();
        let name = match preset {
            CameraPreset::Iso => "Isometric",
            CameraPreset::Front => "Front",
            CameraPreset::Top => "Top",
            CameraPreset::Right => "Right",
            CameraPreset::Reset => "Reset Iso",
        };
        self.status = format!(
            "Camera: {} (Yaw {} deg, Pitch {} deg)",
            name, self.camera.yaw_deg as i32, self.camera.pitch_deg as i32
        );
    }

    pub fn orbit_camera(&mut self, dyaw: f32, dpitch: f32) {
        self.camera.orbit(dyaw, dpitch);
        self.rerender_only();
        self.status = format!(
            "Orbit Yaw {} deg, Pitch {} deg",
            self.camera.yaw_deg as i32, self.camera.pitch_deg as i32
        );
    }

    pub fn zoom_camera(&mut self, zoom_in: bool) {
        self.camera.zoom(if zoom_in { 0.86 } else { 1.16 });
        self.rerender_only();
        self.status = format!("Camera distance: {} mm", self.camera.distance as i32);
    }

    // ------------------------------------------------------------------------
    // Filename & Filesystem I/O (`/home`) — Generic over `FsBackend`
    // ------------------------------------------------------------------------

    pub fn set_filename(&mut self, text: &str) {
        let mut clean = String::new();
        for ch in text.chars() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | ' ') {
                if clean.len() < 40 {
                    clean.push(ch);
                }
            }
        }
        if !clean.trim().is_empty() {
            self.filename = clean.trim().into();
        }
    }

    pub fn push_filename_char(&mut self, ch: char) {
        if (ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-')) && self.filename.len() < 40 {
            self.filename.push(ch);
        }
    }

    pub fn pop_filename_char(&mut self) {
        self.filename.pop();
    }

    fn resolved_path(&self, suffix: &str) -> String {
        let base = self.filename.trim();
        let base = if base.is_empty() { "assembly" } else { base };
        let stem = strip_known_ext(base);
        format!("/home/{}{}", stem, suffix)
    }

    pub fn refresh_home_files(&mut self, fs: &impl FsBackend) {
        let mut found = Vec::new();
        for dir in ["/home", "/home/Documents"] {
            let Ok(entries) = fs.list_dir(dir) else {
                continue;
            };
            for e in entries {
                if e.is_dir {
                    continue;
                }
                let Some(badge) = supported_ext_badge(&e.name) else {
                    continue;
                };
                let full = format!("{}/{}", dir, e.name);
                if found.iter().any(|x: &HomeFileEntry| x.path == full) {
                    continue;
                }
                found.push(HomeFileEntry {
                    name: e.name,
                    path: full,
                    size: e.size,
                    badge,
                });
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let count = found.len();
        self.home_files = found;
        self.file_scroll = self.file_scroll.min(self.home_files.len().saturating_sub(FILES_VISIBLE));
        self.status = format!("Scanned /home: {} 3D CAD file(s)", count);
    }

    pub fn export_stl_binary(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path(".stl");
        let bytes = write_stl_binary(&self.meshes);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log
                .log_error(0, 14, "export.stl_bin", &path, &e);
            return Err(e);
        }
        let tris = self.mass.triangle_count;
        self.refresh_home_files(fs);
        self.status = format!("Exported Binary STL {} ({} tris, {} B)", path, tris, bytes.len());
        self.sem_log.log_file(
            0,
            LogActor::App,
            "export.stl_bin",
            &path,
            &format!("{} tris {}B", tris, bytes.len()),
        );
        Ok(path)
    }

    pub fn export_stl_ascii(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path("_ascii.stl");
        let stem = strip_known_ext(self.filename.trim());
        let bytes = write_stl_ascii(&self.meshes, if stem.is_empty() { "SolidStudio" } else { stem });
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log
                .log_error(0, 15, "export.stl_ascii", &path, &e);
            return Err(e);
        }
        let tris = self.mass.triangle_count;
        self.refresh_home_files(fs);
        self.status = format!("Exported ASCII STL {} ({} tris, {} B)", path, tris, bytes.len());
        self.sem_log.log_file(
            0,
            LogActor::App,
            "export.stl_ascii",
            &path,
            &format!("{} tris {}B", tris, bytes.len()),
        );
        Ok(path)
    }

    pub fn export_obj(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path(".obj");
        let bytes = write_obj(&self.meshes);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(0, 16, "export.obj", &path, &e);
            return Err(e);
        }
        let tris = self.mass.triangle_count;
        self.refresh_home_files(fs);
        self.status = format!("Exported OBJ {} ({} parts, {} tris)", path, self.meshes.len(), tris);
        self.sem_log.log_file(
            0,
            LogActor::App,
            "export.obj",
            &path,
            &format!("{} parts {} tris", self.meshes.len(), tris),
        );
        Ok(path)
    }

    pub fn export_png(&mut self, fs: &mut impl FsBackend) -> Result<String, String> {
        let path = self.resolved_path(".png");
        let bytes = encode_png(&self.renderer.image);
        if let Err(e) = fs.write_file(&path, &bytes) {
            self.sem_log.log_error(0, 17, "export.png", &path, &e);
            return Err(e);
        }
        self.refresh_home_files(fs);
        self.status = format!(
            "Exported PNG {} ({}x{}, {} KiB)",
            path,
            self.renderer.width,
            self.renderer.height,
            ((bytes.len() + 512) / 1024).max(1)
        );
        self.sem_log.log_file(
            0,
            LogActor::App,
            "export.png",
            &path,
            &format!("{}x{} {}B", self.renderer.width, self.renderer.height, bytes.len()),
        );
        Ok(path)
    }

    pub fn import_stl_current(&mut self, fs: &impl FsBackend) -> Result<usize, String> {
        let path = self.resolved_path(".stl");
        self.open_cad_path(&path, fs)
    }

    pub fn import_obj_current(&mut self, fs: &impl FsBackend) -> Result<usize, String> {
        let path = self.resolved_path(".obj");
        self.open_cad_path(&path, fs)
    }

    pub fn open_cad_path(&mut self, path: &str, fs: &impl FsBackend) -> Result<usize, String> {
        const MAX_CAD_BYTES: usize = 8 * 1024 * 1024;
        let bytes = match fs.read_file(path, MAX_CAD_BYTES) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(0, 18, "import.read", path, &e);
                return Err(e);
            }
        };
        let fname = path.rsplit('/').next().unwrap_or(path);
        let low = fname.to_ascii_lowercase();

        if low.ends_with(".obj") {
            let groups = match read_obj(&bytes) {
                Ok(g) => g,
                Err(e) => {
                    self.sem_log.log_error(0, 19, "import.obj", path, &e);
                    return Err(e);
                }
            };
            let mut total_tris = 0usize;
            let mut added = 0usize;
            for (gname, tris) in groups {
                total_tris += tris.len();
                if self.scene.add_imported_mesh(gname, tris).is_some() {
                    added += 1;
                }
            }
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Imported OBJ {} ({} objs, {} tris)", fname, added, total_tris);
            self.sem_log.log_file(
                0,
                LogActor::App,
                "import.obj",
                path,
                &format!("{} objs {} tris", added, total_tris),
            );
            Ok(total_tris)
        } else {
            let (sname, tris) = match read_stl(&bytes) {
                Ok(r) => r,
                Err(e) => {
                    self.sem_log.log_error(0, 18, "import.stl", path, &e);
                    return Err(e);
                }
            };
            let count = tris.len();
            let part_name = if sname == "Imported_STL" {
                String::from(strip_known_ext(fname))
            } else {
                sname
            };
            if self.scene.add_imported_mesh(part_name, tris).is_none() {
                let err = String::from("Part limit reached (32 max)");
                self.sem_log.log_error(0, 18, "import.stl", path, &err);
                return Err(err);
            }
            self.ensure_selected_visible();
            self.rebuild_and_render();
            self.status = format!("Imported STL {} ({} tris)", fname, count);
            self.sem_log.log_file(
                0,
                LogActor::App,
                "import.stl",
                path,
                &format!("{} tris", count),
            );
            Ok(count)
        }
    }

    /// Execute structured semantic viewport commands (for LLM agents calling `NID_VIEWPORT SetValue`):
    /// - `orbit yaw,pitch`
    /// - `zoom dist`
    /// - `view iso|front|top|right|reset`
    /// - `shade edge|solid|wire|xray`
    /// - `add box|cyl|sphere|cone|torus|hex|tube`
    /// - `select idx`
    pub fn execute_viewport_command(&mut self, cmd: &str) -> bool {
        let trimmed = cmd.trim();
        let mut parts = trimmed.splitn(2, ' ');
        let verb = parts.next().unwrap_or("").to_ascii_lowercase();
        let rest = parts.next().unwrap_or("").trim();

        match verb.as_str() {
            "orbit" => {
                let nums: Vec<f32> = rest
                    .split(|c: char| c == ',' || c == ' ')
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse::<f32>().ok())
                    .collect();
                if nums.len() >= 2 {
                    self.camera.yaw_deg = nums[0];
                    self.camera.pitch_deg = nums[1].clamp(-85.0, 85.0);
                    self.rerender_only();
                    self.status = format!("Camera orbit set ({}, {})", nums[0] as i32, nums[1] as i32);
                    return true;
                }
            }
            "zoom" => {
                if let Ok(d) = rest.parse::<f32>() {
                    self.camera.distance = d.clamp(38.0, 420.0);
                    self.rerender_only();
                    self.status = format!("Camera distance set to {} mm", self.camera.distance as i32);
                    return true;
                }
            }
            "view" => {
                let p = match rest.to_ascii_lowercase().as_str() {
                    "iso" => Some(CameraPreset::Iso),
                    "front" => Some(CameraPreset::Front),
                    "top" => Some(CameraPreset::Top),
                    "right" => Some(CameraPreset::Right),
                    "reset" => Some(CameraPreset::Reset),
                    _ => None,
                };
                if let Some(pr) = p {
                    self.set_camera_preset(pr);
                    return true;
                }
            }
            "shade" => {
                let m = match rest.to_ascii_lowercase().as_str() {
                    "edge" | "edges" | "shaded" => Some(ShadingMode::ShadedEdges),
                    "solid" | "phong" => Some(ShadingMode::SolidPhong),
                    "wire" | "wireframe" => Some(ShadingMode::Wireframe),
                    "xray" | "x-ray" => Some(ShadingMode::XRay),
                    _ => None,
                };
                if let Some(sm) = m {
                    self.set_shading(sm);
                    return true;
                }
            }
            "add" => {
                let k = match rest.to_ascii_lowercase().as_str() {
                    "box" => Some(PrimitiveKind::Box),
                    "cyl" | "cylinder" => Some(PrimitiveKind::Cylinder),
                    "sph" | "sphere" => Some(PrimitiveKind::Sphere),
                    "cone" => Some(PrimitiveKind::Cone),
                    "torus" => Some(PrimitiveKind::Torus),
                    "hex" | "hexprism" => Some(PrimitiveKind::HexPrism),
                    "tube" => Some(PrimitiveKind::Tube),
                    _ => None,
                };
                if let Some(kind) = k {
                    self.add_primitive(kind);
                    return true;
                }
            }
            "select" => {
                if let Ok(idx) = rest.parse::<usize>() {
                    if idx < self.scene.parts.len() {
                        self.select_part(idx);
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }
}

/// Format an `f32` to 1 decimal place cleanly on `no_std`.
pub fn fmt_1dp(v: f32) -> String {
    if !v.is_finite() {
        return String::from("0.0");
    }
    let neg = v < 0.0;
    let scaled = (abs_f32(v) * 10.0 + 0.5) as u64;
    let whole = scaled / 10;
    let frac = scaled % 10;
    if neg && scaled > 0 {
        format!("-{}.{}", whole, frac)
    } else {
        format!("{}.{}", whole, frac)
    }
}

fn supported_ext_badge(name: &str) -> Option<&'static str> {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".stl") {
        Some("STL")
    } else if low.ends_with(".obj") {
        Some("OBJ")
    } else {
        None
    }
}

fn strip_known_ext(name: &str) -> &str {
    let low = name.to_ascii_lowercase();
    for ext in ["_ascii.stl", ".stl", ".obj", ".png"] {
        if low.ends_with(ext) && name.len() > ext.len() {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}
