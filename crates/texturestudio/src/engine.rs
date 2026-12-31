//! Layout geometry, hit-testing, state management, 3D/2D viewport coordination,
//! and 4-map PBR PNG + Wavefront OBJ/MTL `FsBackend` export for TextureStudio Pro.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`no_std + alloc`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use gui_core::Rect;
use studio_io::{encode_png, FsBackend, RgbaImage};

use crate::mesh3d::{
    build_obj_and_mtl, render_pbr_preview_cached, Camera3D, MeshKind, MeshLutCache, PREVIEW_RES,
};
use crate::pbr::{pack_rgba, Channel, MaterialPreset, PbrMaps, TEX_SIZE};

pub const WIN_X: i32 = 62;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const ALBEDO_SWATCHES: [u32; 8] = [
    pack_rgba(58, 96, 134, 255),   // Industrial Steel Blue
    pack_rgba(148, 66, 34, 255),   // Oxide Rust
    pack_rgba(234, 186, 62, 255),  // Gold Foil
    pack_rgba(38, 42, 52, 255),    // Carbon Rubber
    pack_rgba(34, 238, 255, 255),  // Neon Cyan
    pack_rgba(220, 62, 74, 255),   // Hazard Red
    pack_rgba(62, 206, 146, 255),  // Emerald Oxide
    pack_rgba(218, 224, 232, 255), // Raw Alloy Silver
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusArea {
    Canvas2D,
    Viewport3D,
    PrefixBox,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    // Row 1 Toolbar
    ResetStarter,
    NewBlank,
    Undo,
    Redo,
    Mesh(MeshKind),
    OrbLeft,
    OrbRight,
    LitLeft,
    LitRight,
    CamReset,
    ExportPbr,
    ExportObj,
    ExportAll,
    // Row 2 Channel & Smart Generators
    Channel(Channel),
    GenEdgeWear,
    GenGrime,
    GenPanelGrid,
    GenBakeNormal,
    NormalStrengthCycle,
    WrapToggle,
    UvGridToggle,
    // Left Sidebar
    Material(MaterialPreset),
    BrushMinus,
    BrushPlus,
    HardnessToggle,
    Tile2x2Toggle,
    ValMinus,
    ValPlus,
    Swatch(usize),
    PrefixBox,
    MiniMap(usize), // 0=Albedo, 1=Roughness, 2=Metallic, 3=HeightNormal
    // 3D Viewport Pane
    Viewport3D,
    YawMinus,
    YawPlus,
    PitchMinus,
    PitchPlus,
    LightRigCycle,
    LightAzMinus,
    LightAzPlus,
    TurntableStep,
    Reset3DView,
    Checker3DToggle,
    // 2D UV Paint Pane
    Canvas2D,
    FillChannel,
    InvertHeight,
    SmoothHeight,
    SharpenAlbedo,
    ShiftWrapHalf,
}

#[derive(Debug, Clone)]
pub struct Layout {
    pub app_ctl_rect: Rect,

    // Row 1 Toolbar
    pub toolbar: Rect,
    pub btn_reset_starter: Rect,
    pub btn_blank: Rect,
    pub btn_undo: Rect,
    pub btn_redo: Rect,
    pub mesh_btns: [(MeshKind, Rect); 4],
    pub btn_orb_left: Rect,
    pub btn_orb_right: Rect,
    pub btn_lit_left: Rect,
    pub btn_lit_right: Rect,
    pub btn_cam_reset: Rect,
    pub btn_exp_pbr: Rect,
    pub btn_exp_obj: Rect,
    pub btn_exp_all: Rect,

    // Row 2 Channel & Smart Generator Strip
    pub strip_bar: Rect,
    pub channel_btns: [(Channel, Rect); 5],
    pub btn_gen_wear: Rect,
    pub btn_gen_grime: Rect,
    pub btn_gen_panels: Rect,
    pub btn_gen_bake: Rect,
    pub btn_norm_str: Rect,
    pub btn_wrap: Rect,
    pub btn_uv_grid: Rect,

    // Left Sidebar
    pub sidebar: Rect,
    pub materials_list_rect: Rect,
    pub material_btns: [(MaterialPreset, Rect); 7],
    pub brush_slider_rect: Rect,
    pub btn_brush_minus: Rect,
    pub btn_brush_plus: Rect,
    pub btn_hardness: Rect,
    pub btn_tile_2x2: Rect,
    pub val_slider_rect: Rect,
    pub btn_val_minus: Rect,
    pub btn_val_plus: Rect,
    pub swatches: [Rect; 8],
    pub prefix_box: Rect,
    pub mini_maps: [Rect; 4],

    // Center-Left 3D PBR Viewport Pane
    pub pane_3d: Rect,
    pub viewport_3d: Rect,
    pub btn_yaw_minus: Rect,
    pub btn_yaw_plus: Rect,
    pub btn_pitch_minus: Rect,
    pub btn_pitch_plus: Rect,
    pub btn_light_rig: Rect,
    pub btn_light_az_minus: Rect,
    pub btn_light_az_plus: Rect,
    pub btn_turntable: Rect,
    pub btn_reset_3d: Rect,
    pub btn_3d_checker: Rect,
    pub info_3d_pill: Rect,

    // Right 2D Seamless UV Paint Pane
    pub pane_2d: Rect,
    pub canvas_2d: Rect,
    pub btn_fill_ch: Rect,
    pub btn_inv_h: Rect,
    pub btn_smooth_h: Rect,
    pub btn_sharpen: Rect,
    pub btn_shift_half: Rect,
    pub uv_readout_pill: Rect,
    pub export_info_pill: Rect,

    // Bottom Status Bar
    pub status_bar: Rect,
}

pub fn layout() -> Layout {
    let toolbar = Rect::from_xywh(8, 36, 884, 34);
    let strip_bar = Rect::from_xywh(8, 74, 884, 32);
    let sidebar = Rect::from_xywh(8, 110, 184, 456);
    let pane_3d = Rect::from_xywh(198, 110, 344, 456);
    let pane_2d = Rect::from_xywh(548, 110, 344, 456);
    let status_bar = Rect::from_xywh(8, 570, 884, 24);

    let mesh_btns = [
        (MeshKind::Sphere, Rect::from_xywh(230, 40, 56, 26)),
        (MeshKind::Cube, Rect::from_xywh(290, 40, 48, 26)),
        (MeshKind::Cylinder, Rect::from_xywh(342, 40, 40, 26)),
        (MeshKind::Torus, Rect::from_xywh(386, 40, 50, 26)),
    ];

    let channel_btns = [
        (Channel::AllPbr, Rect::from_xywh(40, 78, 62, 24)),
        (Channel::Albedo, Rect::from_xywh(106, 78, 56, 24)),
        (Channel::Roughness, Rect::from_xywh(166, 78, 52, 24)),
        (Channel::Metallic, Rect::from_xywh(222, 78, 52, 24)),
        (Channel::HeightNormal, Rect::from_xywh(278, 78, 68, 24)),
    ];

    let material_btns = [
        (MaterialPreset::PaintedSteel, Rect::from_xywh(14, 132, 172, 23)),
        (MaterialPreset::RustyIron, Rect::from_xywh(14, 158, 172, 23)),
        (MaterialPreset::GoldFoil, Rect::from_xywh(14, 184, 172, 23)),
        (MaterialPreset::MatteRubber, Rect::from_xywh(14, 210, 172, 23)),
        (MaterialPreset::NeonEmission, Rect::from_xywh(14, 236, 172, 23)),
        (MaterialPreset::RivetStamp, Rect::from_xywh(14, 262, 172, 23)),
        (MaterialPreset::ScratchEraser, Rect::from_xywh(14, 288, 172, 23)),
    ];

    let mut swatches = [Rect::new(0, 0, 0, 0); 8];
    for i in 0..8 {
        let col = (i % 4) as i32;
        let row = (i / 4) as i32;
        swatches[i] = Rect::from_xywh(14 + col * 44, 400 + row * 23, 40, 19);
    }

    let mut mini_maps = [Rect::new(0, 0, 0, 0); 4];
    for i in 0..4 {
        mini_maps[i] = Rect::from_xywh(14 + (i as i32) * 44, 514, 40, 44);
    }

    Layout {
        app_ctl_rect: Rect::from_xywh(0, 0, WIN_W, 32),

        toolbar,
        btn_reset_starter: Rect::from_xywh(14, 40, 56, 26),
        btn_blank: Rect::from_xywh(74, 40, 48, 26),
        btn_undo: Rect::from_xywh(126, 40, 46, 26),
        btn_redo: Rect::from_xywh(176, 40, 46, 26),
        mesh_btns,
        btn_orb_left: Rect::from_xywh(444, 40, 42, 26),
        btn_orb_right: Rect::from_xywh(490, 40, 42, 26),
        btn_lit_left: Rect::from_xywh(536, 40, 42, 26),
        btn_lit_right: Rect::from_xywh(582, 40, 42, 26),
        btn_cam_reset: Rect::from_xywh(628, 40, 46, 26),
        btn_exp_pbr: Rect::from_xywh(682, 40, 72, 26),
        btn_exp_obj: Rect::from_xywh(758, 40, 68, 26),
        btn_exp_all: Rect::from_xywh(830, 40, 56, 26),

        strip_bar,
        channel_btns,
        btn_gen_wear: Rect::from_xywh(388, 78, 78, 24),
        btn_gen_grime: Rect::from_xywh(470, 78, 56, 24),
        btn_gen_panels: Rect::from_xywh(530, 78, 78, 24),
        btn_gen_bake: Rect::from_xywh(612, 78, 78, 24),
        btn_norm_str: Rect::from_xywh(696, 78, 66, 24),
        btn_wrap: Rect::from_xywh(766, 78, 66, 24),
        btn_uv_grid: Rect::from_xywh(836, 78, 50, 24),

        sidebar,
        materials_list_rect: Rect::from_xywh(14, 132, 172, 179),
        material_btns,
        brush_slider_rect: Rect::from_xywh(14, 318, 90, 22),
        btn_brush_minus: Rect::from_xywh(106, 318, 36, 22),
        btn_brush_plus: Rect::from_xywh(146, 318, 40, 22),
        btn_hardness: Rect::from_xywh(14, 345, 84, 22),
        btn_tile_2x2: Rect::from_xywh(102, 345, 84, 22),
        val_slider_rect: Rect::from_xywh(14, 372, 90, 22),
        btn_val_minus: Rect::from_xywh(106, 372, 36, 22),
        btn_val_plus: Rect::from_xywh(146, 372, 40, 22),
        swatches,
        prefix_box: Rect::from_xywh(14, 466, 172, 26),
        mini_maps,

        pane_3d,
        viewport_3d: Rect::from_xywh(208, 136, 324, 324),
        btn_yaw_minus: Rect::from_xywh(208, 468, 52, 24),
        btn_yaw_plus: Rect::from_xywh(264, 468, 52, 24),
        btn_pitch_minus: Rect::from_xywh(320, 468, 54, 24),
        btn_pitch_plus: Rect::from_xywh(378, 468, 54, 24),
        btn_light_rig: Rect::from_xywh(436, 468, 96, 24),
        btn_light_az_minus: Rect::from_xywh(208, 498, 56, 24),
        btn_light_az_plus: Rect::from_xywh(268, 498, 56, 24),
        btn_turntable: Rect::from_xywh(328, 498, 66, 24),
        btn_reset_3d: Rect::from_xywh(398, 498, 64, 24),
        btn_3d_checker: Rect::from_xywh(466, 498, 66, 24),
        info_3d_pill: Rect::from_xywh(208, 530, 324, 28),

        pane_2d,
        canvas_2d: Rect::from_xywh(558, 136, 324, 324),
        btn_fill_ch: Rect::from_xywh(558, 468, 58, 24),
        btn_inv_h: Rect::from_xywh(620, 468, 62, 24),
        btn_smooth_h: Rect::from_xywh(686, 468, 68, 24),
        btn_sharpen: Rect::from_xywh(758, 468, 62, 24),
        btn_shift_half: Rect::from_xywh(824, 468, 58, 24),
        uv_readout_pill: Rect::from_xywh(558, 498, 324, 24),
        export_info_pill: Rect::from_xywh(558, 530, 324, 28),

        status_bar,
    }
}

pub fn hit_test(l: &Layout, x: i32, y: i32) -> Option<Hit> {
    let pt = |r: Rect| r.contains_point(x, y);

    if pt(l.btn_reset_starter) { return Some(Hit::ResetStarter); }
    if pt(l.btn_blank) { return Some(Hit::NewBlank); }
    if pt(l.btn_undo) { return Some(Hit::Undo); }
    if pt(l.btn_redo) { return Some(Hit::Redo); }
    for &(m, r) in &l.mesh_btns {
        if pt(r) { return Some(Hit::Mesh(m)); }
    }
    if pt(l.btn_orb_left) { return Some(Hit::OrbLeft); }
    if pt(l.btn_orb_right) { return Some(Hit::OrbRight); }
    if pt(l.btn_lit_left) { return Some(Hit::LitLeft); }
    if pt(l.btn_lit_right) { return Some(Hit::LitRight); }
    if pt(l.btn_cam_reset) { return Some(Hit::CamReset); }
    if pt(l.btn_exp_pbr) { return Some(Hit::ExportPbr); }
    if pt(l.btn_exp_obj) { return Some(Hit::ExportObj); }
    if pt(l.btn_exp_all) { return Some(Hit::ExportAll); }

    for &(ch, r) in &l.channel_btns {
        if pt(r) { return Some(Hit::Channel(ch)); }
    }
    if pt(l.btn_gen_wear) { return Some(Hit::GenEdgeWear); }
    if pt(l.btn_gen_grime) { return Some(Hit::GenGrime); }
    if pt(l.btn_gen_panels) { return Some(Hit::GenPanelGrid); }
    if pt(l.btn_gen_bake) { return Some(Hit::GenBakeNormal); }
    if pt(l.btn_norm_str) { return Some(Hit::NormalStrengthCycle); }
    if pt(l.btn_wrap) { return Some(Hit::WrapToggle); }
    if pt(l.btn_uv_grid) { return Some(Hit::UvGridToggle); }

    for &(mat, r) in &l.material_btns {
        if pt(r) { return Some(Hit::Material(mat)); }
    }
    if pt(l.btn_brush_minus) { return Some(Hit::BrushMinus); }
    if pt(l.btn_brush_plus) { return Some(Hit::BrushPlus); }
    if pt(l.btn_hardness) { return Some(Hit::HardnessToggle); }
    if pt(l.btn_tile_2x2) { return Some(Hit::Tile2x2Toggle); }
    if pt(l.btn_val_minus) { return Some(Hit::ValMinus); }
    if pt(l.btn_val_plus) { return Some(Hit::ValPlus); }
    for (i, &r) in l.swatches.iter().enumerate() {
        if pt(r) { return Some(Hit::Swatch(i)); }
    }
    if pt(l.prefix_box) { return Some(Hit::PrefixBox); }
    for (i, &r) in l.mini_maps.iter().enumerate() {
        if pt(r) { return Some(Hit::MiniMap(i)); }
    }

    if pt(l.viewport_3d) { return Some(Hit::Viewport3D); }
    if pt(l.btn_yaw_minus) { return Some(Hit::YawMinus); }
    if pt(l.btn_yaw_plus) { return Some(Hit::YawPlus); }
    if pt(l.btn_pitch_minus) { return Some(Hit::PitchMinus); }
    if pt(l.btn_pitch_plus) { return Some(Hit::PitchPlus); }
    if pt(l.btn_light_rig) { return Some(Hit::LightRigCycle); }
    if pt(l.btn_light_az_minus) { return Some(Hit::LightAzMinus); }
    if pt(l.btn_light_az_plus) { return Some(Hit::LightAzPlus); }
    if pt(l.btn_turntable) { return Some(Hit::TurntableStep); }
    if pt(l.btn_reset_3d) { return Some(Hit::Reset3DView); }
    if pt(l.btn_3d_checker) { return Some(Hit::Checker3DToggle); }

    if pt(l.canvas_2d) { return Some(Hit::Canvas2D); }
    if pt(l.btn_fill_ch) { return Some(Hit::FillChannel); }
    if pt(l.btn_inv_h) { return Some(Hit::InvertHeight); }
    if pt(l.btn_smooth_h) { return Some(Hit::SmoothHeight); }
    if pt(l.btn_sharpen) { return Some(Hit::SharpenAlbedo); }
    if pt(l.btn_shift_half) { return Some(Hit::ShiftWrapHalf); }

    None
}

pub struct AppState {
    pub maps: PbrMaps,
    pub mesh: MeshKind,
    pub cam: Camera3D,
    pub mesh_cache: MeshLutCache,
    pub preview_3d: RgbaImage,
    pub preview_3d_dirty: bool,
    pub channel: Channel,
    pub material: MaterialPreset,
    pub brush_size: i32,
    pub brush_hard: bool,
    pub wrap_mode: bool,
    pub tile_2x2: bool,
    pub uv_grid: bool,
    pub custom_albedo: u32,
    pub channel_value: u8,
    pub export_prefix: String,
    pub focus: FocusArea,
    pub hover_uv: Option<(usize, usize)>,
    pub last_export_summary: String,
    pub status: String,
    pub sem_log: SemanticLogger,
    clock_ms: u64,
}

impl AppState {
    pub fn new() -> Self {
        let maps = PbrMaps::new_scifi_alloy_starter();
        let mesh = MeshKind::Sphere;
        let cam = Camera3D::default();
        let mut mesh_cache = MeshLutCache::new(PREVIEW_RES);
        let preview_3d = render_pbr_preview_cached(&maps, mesh, cam, &mut mesh_cache);
        let mut sem_log = SemanticLogger::new("texturestudio");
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
            "texturestudio",
            "256x256 Sci-Fi Alloy PBR + 3D Sphere",
        );
        Self {
            maps,
            mesh,
            cam,
            mesh_cache,
            preview_3d,
            preview_3d_dirty: false,
            channel: Channel::AllPbr,
            material: MaterialPreset::GoldFoil,
            brush_size: 12,
            brush_hard: false,
            wrap_mode: true,
            tile_2x2: false,
            uv_grid: false,
            custom_albedo: ALBEDO_SWATCHES[2],
            channel_value: 200,
            export_prefix: String::from("scifi_panel"),
            focus: FocusArea::Canvas2D,
            hover_uv: None,
            last_export_summary: String::from("Ready: /home/scifi_panel_{albedo,roughness,metallic,normal}.png + .obj/.mtl"),
            status: String::from("Brushed Sci-Fi Alloy Panel loaded — 256x256 PBR + Cook-Torrance 3D"),
            sem_log,
            clock_ms: 0,
        }
    }

    pub fn set_clock_ms(&mut self, ts_ms: u64) {
        self.clock_ms = ts_ms;
    }

    pub fn clock_ms(&self) -> u64 {
        self.clock_ms
    }

    pub fn rerender_3d(&mut self) {
        #[cfg(target_os = "none")]
        {
            self.preview_3d_dirty = true;
        }
        #[cfg(not(target_os = "none"))]
        {
            self.preview_3d =
                render_pbr_preview_cached(&self.maps, self.mesh, self.cam, &mut self.mesh_cache);
            self.preview_3d_dirty = false;
        }
    }

    pub fn flush_preview_3d(&mut self) {
        if self.preview_3d_dirty {
            self.preview_3d =
                render_pbr_preview_cached(&self.maps, self.mesh, self.cam, &mut self.mesh_cache);
            self.preview_3d_dirty = false;
        }
    }

    pub fn set_mesh(&mut self, mesh: MeshKind) {
        self.mesh = mesh;
        self.rerender_3d();
        self.status = format!("3D Mesh switched to {}", mesh.label());
    }

    pub fn cycle_mesh(&mut self) {
        let next = match self.mesh {
            MeshKind::Sphere => MeshKind::Cube,
            MeshKind::Cube => MeshKind::Cylinder,
            MeshKind::Cylinder => MeshKind::Torus,
            MeshKind::Torus => MeshKind::Sphere,
        };
        self.set_mesh(next);
    }

    pub fn set_channel(&mut self, ch: Channel) {
        self.channel = ch;
        self.status = format!("Active Channel: {}", ch.label());
    }

    pub fn set_material(&mut self, mat: MaterialPreset) {
        self.material = mat;
        self.custom_albedo = mat.props().albedo;
        self.channel = Channel::AllPbr;
        self.status = format!("Material Brush: {}", mat.label());
    }

    pub fn adjust_brush_size(&mut self, delta: i32) {
        self.set_brush_size(self.brush_size + delta);
    }

    pub fn set_brush_size(&mut self, size: i32) {
        self.brush_size = size.clamp(2, 40);
        self.status = format!("Brush radius: {} px", self.brush_size);
    }

    pub fn toggle_hardness(&mut self) {
        self.brush_hard = !self.brush_hard;
        self.status = if self.brush_hard {
            String::from("Brush Tip: Hard")
        } else {
            String::from("Brush Tip: Soft")
        };
    }

    pub fn toggle_wrap(&mut self) {
        self.wrap_mode = !self.wrap_mode;
        self.status = if self.wrap_mode {
            String::from("Seamless UV Wrap Painting: ON")
        } else {
            String::from("Seamless UV Wrap Painting: OFF (clamped)")
        };
    }

    pub fn toggle_tile_2x2(&mut self) {
        self.tile_2x2 = !self.tile_2x2;
        self.status = if self.tile_2x2 {
            String::from("2D UV View: 2x2 Seamless Tile Preview")
        } else {
            String::from("2D UV View: 1x1 Single UV Tile")
        };
    }

    pub fn toggle_uv_grid(&mut self) {
        self.uv_grid = !self.uv_grid;
        self.status = if self.uv_grid {
            String::from("2D UV Grid Overlay: ON")
        } else {
            String::from("2D UV Grid Overlay: OFF")
        };
    }

    pub fn adjust_channel_value(&mut self, delta: i32) {
        self.set_channel_value((self.channel_value as i32 + delta).clamp(0, 255) as u8);
    }

    pub fn set_channel_value(&mut self, val: u8) {
        self.channel_value = val;
        self.status = format!("Channel paint value: {}", self.channel_value);
    }

    pub fn set_normal_strength(&mut self, strength: u8) {
        self.maps.normal_strength = strength.clamp(1, 3);
        self.maps.bake_normal_map();
        self.rerender_3d();
        self.status = format!("Sobel Normal Strength: {}x", self.maps.normal_strength);
    }

    pub fn orbit(&mut self, dyaw: i32, dpitch: i32) {
        self.cam.yaw_deg = (self.cam.yaw_deg + dyaw).rem_euclid(360);
        self.cam.pitch_deg = (self.cam.pitch_deg + dpitch).clamp(-80, 80);
        self.rerender_3d();
        self.status = format!("3D Orbit: Yaw {} deg, Pitch {} deg", self.cam.yaw_deg, self.cam.pitch_deg);
    }

    pub fn rotate_light(&mut self, dazim: i32, delev: i32) {
        self.cam.light_azim_deg = (self.cam.light_azim_deg + dazim).rem_euclid(360);
        self.cam.light_elev_deg = (self.cam.light_elev_deg + delev).clamp(-60, 80);
        self.rerender_3d();
        self.status = format!(
            "Key Light: Azim {} deg, Elev {} deg",
            self.cam.light_azim_deg, self.cam.light_elev_deg
        );
    }

    pub fn reset_camera(&mut self) {
        self.cam = Camera3D::default();
        self.rerender_3d();
        self.status = String::from("3D Camera & Studio Light reset");
    }

    pub fn cycle_light_rig(&mut self) {
        self.cam.rig = self.cam.rig.next();
        self.rerender_3d();
        self.status = format!("Studio Lighting Rig: {}", self.cam.rig.label());
    }

    pub fn toggle_3d_checker(&mut self) {
        self.cam.uv_checker = !self.cam.uv_checker;
        self.rerender_3d();
        self.status = if self.cam.uv_checker {
            String::from("3D UV Checker Overlay: ON")
        } else {
            String::from("3D UV Checker Overlay: OFF")
        };
    }

    pub fn cycle_normal_strength(&mut self) {
        self.maps.normal_strength = (self.maps.normal_strength % 3) + 1;
        self.maps.bake_normal_map();
        self.rerender_3d();
        self.status = format!("Sobel Normal Strength: {}x", self.maps.normal_strength);
    }

    pub fn reset_starter(&mut self) {
        self.maps.push_undo();
        self.maps.fill_scifi_alloy_starter();
        self.maps.bake_normal_map();
        self.rerender_3d();
        self.status = String::from("Restored Brushed Sci-Fi Alloy Panel starter");
    }

    pub fn new_blank(&mut self) {
        self.maps.push_undo();
        self.maps.albedo.fill(pack_rgba(128, 138, 152, 255));
        self.maps.roughness.fill(128);
        self.maps.metallic.fill(128);
        self.maps.height.fill(128);
        self.maps.emission.fill(0);
        self.maps.bake_normal_map();
        self.rerender_3d();
        self.status = String::from("Cleared to flat neutral 256x256 PBR maps");
    }

    pub fn undo(&mut self) -> bool {
        if self.maps.undo() {
            self.rerender_3d();
            self.status = format!("Undo (remaining: {})", self.maps.undo_len());
            true
        } else {
            self.status = String::from("Nothing to undo");
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.maps.redo() {
            self.rerender_3d();
            self.status = format!("Redo (remaining: {})", self.maps.redo_len());
            true
        } else {
            self.status = String::from("Nothing to redo");
            false
        }
    }

    pub fn run_edge_wear(&mut self) {
        self.maps.apply_smart_edge_wear();
        self.rerender_3d();
        self.status = String::from("Applied Smart Generator: Edge Wear");
    }

    pub fn run_grime_noise(&mut self) {
        self.maps.apply_smart_grime_noise();
        self.rerender_3d();
        self.status = String::from("Applied Smart Generator: Cavity Grime Noise");
    }

    pub fn run_panel_grid(&mut self) {
        self.maps.apply_smart_panel_grid();
        self.rerender_3d();
        self.status = String::from("Applied Smart Generator: 4x4 Armored Panel Grid");
    }

    pub fn run_bake_normal(&mut self) {
        self.maps.bake_normal_map();
        self.rerender_3d();
        self.status = format!("Baked Sobel Normal Map ({}x strength)", self.maps.normal_strength);
    }

    pub fn fill_active_channel(&mut self) {
        self.maps.fill_channel(self.channel, self.material, self.custom_albedo, self.channel_value);
        self.rerender_3d();
        self.status = format!("Filled {} channel", self.channel.short_label());
    }

    pub fn invert_height(&mut self) {
        self.maps.invert_height();
        self.rerender_3d();
        self.status = String::from("Inverted Height map & re-baked Sobel normals");
    }

    pub fn smooth_height(&mut self) {
        self.maps.smooth_height();
        self.rerender_3d();
        self.status = String::from("Smoothed Height map (3x3 Gaussian) & re-baked normals");
    }

    pub fn sharpen_albedo(&mut self) {
        self.maps.sharpen_albedo();
        self.rerender_3d();
        self.status = String::from("Sharpened Albedo detail");
    }

    pub fn shift_wrap_half(&mut self) {
        self.maps.shift_wrap_half();
        self.rerender_3d();
        self.status = String::from("Shifted UV maps by (+128, +128) seamless wrap offset");
    }

    pub fn set_export_prefix(&mut self, s: &str) {
        let mut clean = String::new();
        for ch in s.trim().chars() {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                clean.push(ch);
                if clean.len() >= 28 {
                    break;
                }
            }
        }
        if clean.is_empty() {
            clean.push_str("material");
        }
        self.export_prefix = clean;
    }

    pub fn push_prefix_char(&mut self, ch: char) {
        if (ch.is_ascii_alphanumeric() || ch == '_' || ch == '-') && self.export_prefix.len() < 28 {
            self.export_prefix.push(ch);
        }
    }

    pub fn pop_prefix_char(&mut self) {
        self.export_prefix.pop();
    }

    pub fn sanitized_prefix(&self) -> String {
        if self.export_prefix.is_empty() {
            String::from("material")
        } else {
            self.export_prefix.clone()
        }
    }

    /// Map a pointer position `(x, y)` inside `canvas_2d` into UV pixel coordinates `(0..256, 0..256)`.
    pub fn screen_to_uv(&self, x: i32, y: i32, canvas_rect: Rect) -> Option<(i32, i32)> {
        if !canvas_rect.contains_point(x, y) || canvas_rect.width() <= 0 || canvas_rect.height() <= 0 {
            return None;
        }
        let mult = if self.tile_2x2 { 2 } else { 1 };
        let u = (((x - canvas_rect.left) * (TEX_SIZE as i32) * mult) / canvas_rect.width()) & 255;
        let v = (((y - canvas_rect.top) * (TEX_SIZE as i32) * mult) / canvas_rect.height()) & 255;
        Some((u, v))
    }

    pub fn screen_to_uv_clamped(&self, x: i32, y: i32, canvas_rect: Rect) -> (i32, i32) {
        let w = canvas_rect.width().max(1);
        let h = canvas_rect.height().max(1);
        let mult = if self.tile_2x2 { 2 } else { 1 };
        let rx = (x - canvas_rect.left) * (TEX_SIZE as i32) * mult / w;
        let ry = (y - canvas_rect.top) * (TEX_SIZE as i32) * mult / h;
        if self.wrap_mode {
            (rx.rem_euclid(TEX_SIZE as i32), ry.rem_euclid(TEX_SIZE as i32))
        } else {
            (rx.clamp(0, 255), ry.clamp(0, 255))
        }
    }

    pub fn paint_stroke(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        self.maps.stroke_segment(
            x0,
            y0,
            x1,
            y1,
            self.brush_size,
            self.brush_hard,
            self.wrap_mode,
            self.channel,
            self.material,
            self.custom_albedo,
            self.channel_value,
        );
        self.rerender_3d();
    }

    /// Export full 4-map PBR PNG set (`<prefix>_albedo.png`, `_roughness.png`, `_metallic.png`,
    /// `_normal.png`) to `/home/` via `studio_io::encode_png`.
    pub fn export_pbr_pngs(&mut self, fs: &mut impl FsBackend) -> Result<Vec<String>, String> {
        let ts = self.clock_ms;
        let base = self.sanitized_prefix();
        self.maps.bake_normal_map();
        let files = [
            (format!("/home/{}_albedo.png", base), encode_png(&self.maps.albedo_image())),
            (format!("/home/{}_roughness.png", base), encode_png(&self.maps.roughness_image())),
            (format!("/home/{}_metallic.png", base), encode_png(&self.maps.metallic_image())),
            (format!("/home/{}_normal.png", base), encode_png(&self.maps.normal_image())),
        ];
        let mut written = Vec::with_capacity(4);
        let mut total_bytes = 0usize;
        for (path, bytes) in &files {
            if let Err(e) = fs.write_file(path, bytes) {
                self.sem_log.log_error(ts, 0, "export.pbr", path, &e);
                return Err(e);
            }
            total_bytes += bytes.len();
            written.push(path.clone());
        }
        self.last_export_summary = format!(
            "Saved 4 PBR PNGs: /home/{}_*.png ({} KiB)",
            base,
            (total_bytes + 512) / 1024
        );
        self.status = self.last_export_summary.clone();
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.pbr",
            &format!("/home/{}_*.png", base),
            &format!("4 maps, {} KiB", (total_bytes + 512) / 1024),
        );
        Ok(written)
    }

    /// Export Wavefront `.obj` + `.mtl` referencing the 4 PBR PNG maps.
    pub fn export_obj_mtl(&mut self, fs: &mut impl FsBackend) -> Result<(String, String), String> {
        let ts = self.clock_ms;
        let base = self.sanitized_prefix();
        let (obj, mtl) = build_obj_and_mtl(self.mesh, &base);
        let obj_path = format!("/home/{}.obj", base);
        let mtl_path = format!("/home/{}.mtl", base);
        if let Err(e) = fs.write_file(&obj_path, obj.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.obj", &obj_path, &e);
            return Err(e);
        }
        if let Err(e) = fs.write_file(&mtl_path, mtl.as_bytes()) {
            self.sem_log.log_error(ts, 0, "export.mtl", &mtl_path, &e);
            return Err(e);
        }
        self.last_export_summary = format!(
            "Saved {} + {} ({} B)",
            obj_path,
            mtl_path,
            obj.len() + mtl.len()
        );
        self.status = self.last_export_summary.clone();
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "export.obj",
            &obj_path,
            &format!("OBJ+MTL {} B", obj.len() + mtl.len()),
        );
        Ok((obj_path, mtl_path))
    }

    /// Export all 6 industry files (4 PBR PNGs + `.obj` + `.mtl`) in one shot.
    pub fn export_full_pack(&mut self, fs: &mut impl FsBackend) -> Result<Vec<String>, String> {
        let mut paths = self.export_pbr_pngs(fs)?;
        let (obj_p, mtl_p) = self.export_obj_mtl(fs)?;
        paths.push(obj_p);
        paths.push(mtl_p);
        let base = self.sanitized_prefix();
        self.last_export_summary = format!("Exported 6 files: /home/{} (4 PBR PNG + OBJ/MTL)", base);
        self.status = self.last_export_summary.clone();
        Ok(paths)
    }

    /// Parse semantic `SetValue` commands sent directly to the 2D UV Canvas node.
    /// Supported: `"stroke x0,y0,x1,y1"`, `"stamp x,y"`, `"color #RRGGBB"`, `"val 0..255"`.
    pub fn execute_uv_command(&mut self, cmd: &str) -> bool {
        let trimmed = cmd.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(verb) = parts.next() else {
            return false;
        };
        let rest = parts.next().unwrap_or("");
        match verb {
            "stroke" => {
                let nums: Vec<i32> = rest.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if nums.len() == 4 {
                    self.maps.push_undo();
                    self.paint_stroke(nums[0], nums[1], nums[2], nums[3]);
                    self.status = format!("UV stroke ({},{})->({},{})", nums[0], nums[1], nums[2], nums[3]);
                    true
                } else {
                    false
                }
            }
            "stamp" => {
                let nums: Vec<i32> = rest.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if nums.len() == 2 {
                    self.maps.push_undo();
                    self.maps.stamp_rivet(nums[0], nums[1], (self.brush_size / 2).clamp(3, 18), self.wrap_mode);
                    self.maps.bake_normal_map();
                    self.rerender_3d();
                    self.status = format!("Stamped rivet at ({},{})", nums[0], nums[1]);
                    true
                } else {
                    false
                }
            }
            "color" => {
                let hex = rest.trim_start_matches('#');
                if hex.len() == 6 {
                    if let Ok(v) = u32::from_str_radix(hex, 16) {
                        let r = ((v >> 16) & 0xFF) as u8;
                        let g = ((v >> 8) & 0xFF) as u8;
                        let b = (v & 0xFF) as u8;
                        self.custom_albedo = pack_rgba(r, g, b, 255);
                        self.status = format!("Albedo color set to #{:02X}{:02X}{:02X}", r, g, b);
                        return true;
                    }
                }
                false
            }
            "val" => {
                if let Ok(v) = rest.parse::<u8>() {
                    self.channel_value = v;
                    self.status = format!("Channel value set to {}", v);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Parse semantic `SetValue` commands sent directly to the 3D PBR Viewport node.
    /// Supported: `"orbit yaw,pitch"`, `"light azim,elev"`, `"mesh sphere|cube|cylinder|torus"`.
    pub fn execute_3d_command(&mut self, cmd: &str) -> bool {
        let trimmed = cmd.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(verb) = parts.next() else {
            return false;
        };
        let rest = parts.next().unwrap_or("");
        match verb {
            "orbit" => {
                let nums: Vec<i32> = rest.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if nums.len() == 2 {
                    self.cam.yaw_deg = nums[0].rem_euclid(360);
                    self.cam.pitch_deg = nums[1].clamp(-80, 80);
                    self.rerender_3d();
                    self.status = format!("3D Orbit set to ({}, {})", self.cam.yaw_deg, self.cam.pitch_deg);
                    true
                } else {
                    false
                }
            }
            "light" => {
                let nums: Vec<i32> = rest.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                if nums.len() == 2 {
                    self.cam.light_azim_deg = nums[0].rem_euclid(360);
                    self.cam.light_elev_deg = nums[1].clamp(-60, 80);
                    self.rerender_3d();
                    self.status = format!("3D Light set to ({}, {})", self.cam.light_azim_deg, self.cam.light_elev_deg);
                    true
                } else {
                    false
                }
            }
            "mesh" => {
                let m = match rest.to_ascii_lowercase().as_str() {
                    "sphere" => Some(MeshKind::Sphere),
                    "cube" => Some(MeshKind::Cube),
                    "cylinder" | "cyl" => Some(MeshKind::Cylinder),
                    "torus" => Some(MeshKind::Torus),
                    _ => None,
                };
                if let Some(mk) = m {
                    self.set_mesh(mk);
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }
}
