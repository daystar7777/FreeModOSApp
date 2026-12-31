//! PoseSketch — Core document engine, 24-level Undo/Redo, cached 3D viewport framebuffer,
//! joint handle picking, and industry format I/O (`PNG`, `SVG`, `.pose.json`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::{FsBackend, RgbaImage};

use crate::export::{
    export_pose_png, export_pose_svg, parse_pose_json, serialize_pose_json, PoseFileData,
};
use crate::layout::{Axis, VIEWPORT_RECT};
use crate::math3d::{CameraBasis, CameraState, LightState};
use crate::render3d::{render_stage, DisplayMode, Joint2D, RenderOptions};
use crate::skeleton::{
    EvaluatedPose, JointAngles, PoseData, PosePreset, JOINT_COUNT, JOINT_SPECS, J_L_SHOULDER,
};

pub const MAX_UNDO: usize = 24;
pub const DEFAULT_POSE_PATH: &str = "/home/pose.pose.json";
pub const DEFAULT_PNG_PATH: &str = "/home/pose_ref.png";
pub const DEFAULT_SVG_PATH: &str = "/home/pose_guide.svg";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraPreset {
    Hero34,
    Front,
    Side,
    LowAngle,
}

impl CameraPreset {
    pub const ALL: [Self; 4] = [Self::Hero34, Self::Front, Self::Side, Self::LowAngle];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Hero34 => "3/4 Hero",
            Self::Front => "Front",
            Self::Side => "Side",
            Self::LowAngle => "Low Angle",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Hero34 => "3/4",
            Self::Front => "Front",
            Self::Side => "Side",
            Self::LowAngle => "Low",
        }
    }

    pub const fn state(self) -> CameraState {
        match self {
            Self::Hero34 => CameraState::HERO_34,
            Self::Front => CameraState::FRONT,
            Self::Side => CameraState::SIDE,
            Self::LowAngle => CameraState::LOW_ANGLE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightPreset {
    Rembrandt,
    TopKey,
    RimBack,
}

impl LightPreset {
    pub const ALL: [Self; 3] = [Self::Rembrandt, Self::TopKey, Self::RimBack];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Rembrandt => "Rembrandt Key",
            Self::TopKey => "Top Studio Key",
            Self::RimBack => "Rim Backlight",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Rembrandt => "Rembr",
            Self::TopKey => "Top",
            Self::RimBack => "Rim",
        }
    }

    pub const fn state(self) -> LightState {
        match self {
            Self::Rembrandt => LightState::REMBRANDT,
            Self::TopKey => LightState::TOP_KEY,
            Self::RimBack => LightState::RIM_BACK,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub pose: PoseData,
    pub pose_name: String,
    pub active_preset: Option<PosePreset>,
    pub camera: CameraState,
    pub light: LightState,
}

pub struct PoseDocument {
    pub pose: PoseData,
    pub pose_name: String,
    pub active_preset: Option<PosePreset>,
    pub selected_joint: usize,
    pub angle_step: i16,
    pub camera: CameraState,
    pub light: LightState,
    pub display_mode: DisplayMode,
    pub grid_visible: bool,
    pub show_handles: bool,
    pub file_path: String,
    pub focus: FocusField,
    pub status: String,
    pub sem_log: SemanticLogger,

    pub undo_stack: Vec<Snapshot>,
    pub redo_stack: Vec<Snapshot>,

    // Cached 3D evaluation & viewport framebuffer (heap allocated)
    pub evaluated: EvaluatedPose,
    pub cached_img: RgbaImage,
    pub depth_buf: Vec<i32>,
    pub joints_2d: [Joint2D; JOINT_COUNT],
    pub render_dirty: bool,
    pub render_count: u64,
}

impl PoseDocument {
    pub fn new() -> Self {
        let vp_w = VIEWPORT_RECT.width() as u32;
        let vp_h = VIEWPORT_RECT.height() as u32;
        let initial_pose = PosePreset::HeroAction.pose_data();
        let evaluated = EvaluatedPose::evaluate(&initial_pose);
        let cached_img = RgbaImage::new(vp_w, vp_h, RgbaImage::pack(22, 26, 36, 255))
            .expect("viewport dimensions valid");
        let depth_buf = alloc::vec![i32::MAX; (vp_w as usize) * (vp_h as usize)];

        let mut doc = Self {
            pose: initial_pose,
            pose_name: String::from(PosePreset::HeroAction.name()),
            active_preset: Some(PosePreset::HeroAction),
            selected_joint: J_L_SHOULDER,
            angle_step: 15,
            camera: CameraState::HERO_34,
            light: LightState::REMBRANDT,
            display_mode: DisplayMode::ShadedClay,
            grid_visible: true,
            show_handles: true,
            file_path: String::from(DEFAULT_POSE_PATH),
            focus: FocusField::None,
            status: String::from("Hero Action ready — drag stage to orbit, click joint or adjust FK"),
            sem_log: SemanticLogger::new("posesketch"),
            undo_stack: Vec::with_capacity(MAX_UNDO),
            redo_stack: Vec::with_capacity(MAX_UNDO),
            evaluated,
            cached_img,
            depth_buf,
            joints_2d: [Joint2D::default(); JOINT_COUNT],
            render_dirty: true,
            render_count: 0,
        };
        doc.ensure_rendered();
        doc
    }

    fn take_snapshot(&self) -> Snapshot {
        Snapshot {
            pose: self.pose,
            pose_name: self.pose_name.clone(),
            active_preset: self.active_preset,
            camera: self.camera,
            light: self.light,
        }
    }

    fn restore_snapshot(&mut self, snap: Snapshot) {
        self.pose = snap.pose;
        self.pose_name = snap.pose_name;
        self.active_preset = snap.active_preset;
        self.camera = snap.camera;
        self.light = snap.light;
        self.mark_dirty();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.take_snapshot());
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
            self.status = String::from("Nothing to undo");
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.take_snapshot());
        self.restore_snapshot(prev);
        self.status = format!("Undo ({} remaining)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.take_snapshot());
        self.restore_snapshot(next);
        self.status = format!("Redo ({} remaining)", self.redo_stack.len());
        true
    }

    #[inline]
    pub fn mark_dirty(&mut self) {
        self.evaluated = EvaluatedPose::evaluate(&self.pose);
        self.render_dirty = true;
    }

    /// Re-render the cached 3D viewport framebuffer ONLY when `render_dirty` is true.
    pub fn ensure_rendered(&mut self) {
        if !self.render_dirty {
            return;
        }
        let vp_w = self.cached_img.width as i32;
        let vp_h = self.cached_img.height as i32;
        let cam = CameraBasis::build(self.camera, vp_w, vp_h);
        let opts = RenderOptions {
            mode: self.display_mode,
            grid_visible: self.grid_visible,
            show_handles: self.show_handles,
            selected_joint: self.selected_joint,
        };
        self.joints_2d = render_stage(
            &mut self.cached_img,
            &mut self.depth_buf,
            &self.evaluated,
            &cam,
            self.light,
            opts,
        );
        self.render_dirty = false;
        self.render_count = self.render_count.wrapping_add(1);
    }

    pub fn camera_basis(&self) -> CameraBasis {
        CameraBasis::build(
            self.camera,
            self.cached_img.width as i32,
            self.cached_img.height as i32,
        )
    }

    pub fn select_joint(&mut self, idx: usize) {
        if idx < JOINT_COUNT {
            self.selected_joint = idx;
            self.focus = FocusField::None;
            self.render_dirty = true;
            let a = self.pose.angles[idx];
            self.status = format!(
                "Joint: {} (X:{}° Y:{}° Z:{}°)",
                JOINT_SPECS[idx].name, a.pitch, a.yaw, a.roll
            );
        }
    }

    /// Pick closest visible 2D projected joint handle within `16px` of viewport-local `(vx, vy)`.
    pub fn pick_joint_at(&mut self, vx: i32, vy: i32) -> Option<usize> {
        self.ensure_rendered();
        let mut best: Option<(usize, i32, i32)> = None; // (idx, dist2, depth)
        for (idx, j) in self.joints_2d.iter().enumerate() {
            if !j.visible {
                continue;
            }
            let dx = vx - j.sx;
            let dy = vy - j.sy;
            let d2 = dx * dx + dy * dy;
            if d2 <= 16 * 16 {
                let replace = match best {
                    None => true,
                    Some((_, bd2, bdepth)) => d2 < bd2 || (d2 == bd2 && j.depth < bdepth),
                };
                if replace {
                    best = Some((idx, d2, j.depth));
                }
            }
        }
        if let Some((idx, _, _)) = best {
            self.select_joint(idx);
            Some(idx)
        } else {
            None
        }
    }

    pub fn apply_pose_preset(&mut self, preset: PosePreset) {
        self.push_undo();
        self.pose = preset.pose_data();
        self.pose_name = String::from(preset.name());
        self.active_preset = Some(preset);
        self.focus = FocusField::None;
        self.mark_dirty();
        self.status = format!("Pose preset: {}", preset.name());
    }

    pub fn adjust_selected_axis(&mut self, axis: Axis, delta: i16) {
        self.push_undo();
        self.adjust_selected_axis_no_undo(axis, delta);
    }

    pub fn adjust_selected_axis_no_undo(&mut self, axis: Axis, delta: i16) {
        let idx = self.selected_joint.min(JOINT_COUNT - 1);
        let mut a = self.pose.angles[idx];
        match axis {
            Axis::PitchX => a.pitch = a.pitch.saturating_add(delta),
            Axis::YawY => a.yaw = a.yaw.saturating_add(delta),
            Axis::RollZ => a.roll = a.roll.saturating_add(delta),
        }
        self.pose.angles[idx] = a.clamped();
        self.active_preset = None;
        self.mark_dirty();
        let a = self.pose.angles[idx];
        self.status = format!(
            "{} -> X:{}° Y:{}° Z:{}°",
            JOINT_SPECS[idx].name, a.pitch, a.yaw, a.roll
        );
    }

    pub fn set_selected_axis_value(&mut self, axis: Axis, deg: i16) {
        let idx = self.selected_joint.min(JOINT_COUNT - 1);
        let mut a = self.pose.angles[idx];
        match axis {
            Axis::PitchX => a.pitch = deg,
            Axis::YawY => a.yaw = deg,
            Axis::RollZ => a.roll = deg,
        }
        self.pose.angles[idx] = a.clamped();
        self.active_preset = None;
        self.mark_dirty();
        let a = self.pose.angles[idx];
        self.status = format!(
            "{} -> X:{}° Y:{}° Z:{}°",
            JOINT_SPECS[idx].name, a.pitch, a.yaw, a.roll
        );
    }

    pub fn set_joint_angles(&mut self, idx: usize, pitch: i16, yaw: i16, roll: i16) {
        if idx >= JOINT_COUNT {
            return;
        }
        self.push_undo();
        self.selected_joint = idx;
        self.pose.angles[idx] = JointAngles::new(pitch, yaw, roll).clamped();
        self.active_preset = None;
        self.mark_dirty();
        let a = self.pose.angles[idx];
        self.status = format!(
            "{} set to X:{}° Y:{}° Z:{}°",
            JOINT_SPECS[idx].name, a.pitch, a.yaw, a.roll
        );
    }

    pub fn reset_selected_joint(&mut self) {
        self.push_undo();
        let idx = self.selected_joint.min(JOINT_COUNT - 1);
        self.pose.angles[idx] = JointAngles::ZERO;
        self.active_preset = None;
        self.mark_dirty();
        self.status = format!("Reset joint {}", JOINT_SPECS[idx].name);
    }

    pub fn mirror_pose(&mut self) {
        self.push_undo();
        self.pose.mirror_lr();
        self.selected_joint = JOINT_SPECS[self.selected_joint].mirror;
        self.active_preset = None;
        self.mark_dirty();
        self.status = String::from("Mirrored pose Left <-> Right");
    }

    pub fn reset_pose(&mut self) {
        self.push_undo();
        self.pose = PosePreset::Standing.pose_data();
        self.pose_name = String::from(PosePreset::Standing.name());
        self.active_preset = Some(PosePreset::Standing);
        self.mark_dirty();
        self.status = String::from("Pose reset to Standing");
    }

    pub fn toggle_angle_step(&mut self) {
        self.angle_step = if self.angle_step == 15 { 5 } else { 15 };
        self.status = format!("FK step increment: ±{}°", self.angle_step);
    }

    pub fn set_angle_step(&mut self, step: i16) -> bool {
        if step != 5 && step != 15 {
            return false;
        }
        self.angle_step = step;
        self.status = format!("FK step increment: ±{}°", self.angle_step);
        true
    }

    pub fn select_joint_by_query(&mut self, query: &str) -> bool {
        let q = query.trim();
        if q.is_empty() {
            return false;
        }
        if let Ok(idx) = q.parse::<usize>() {
            if idx < JOINT_COUNT {
                self.select_joint(idx);
                return true;
            }
            return false;
        }
        let q_low: String = q.chars().map(|c| c.to_ascii_lowercase()).collect();
        if let Some(pos) = JOINT_SPECS.iter().position(|spec| {
            let n: String = spec.name.chars().map(|c| c.to_ascii_lowercase()).collect();
            n == q_low || n.contains(q_low.as_str())
        }) {
            self.select_joint(pos);
            return true;
        }
        false
    }

    pub fn set_selected_axis_with_undo(&mut self, axis: Axis, deg: i16) {
        self.push_undo();
        self.set_selected_axis_value(axis, deg);
    }

    pub fn set_camera_yaw(&mut self, yaw: i32, record_undo: bool) {
        if record_undo {
            self.push_undo();
        }
        self.camera.yaw_deg = yaw;
        self.camera.clamp();
        self.render_dirty = true;
        self.status = format!(
            "Camera Yaw:{}° Pitch:{}° Zoom:{}%",
            self.camera.yaw_deg, self.camera.pitch_deg, self.camera.zoom_pct
        );
    }

    pub fn set_camera_pitch(&mut self, pitch: i32, record_undo: bool) {
        if record_undo {
            self.push_undo();
        }
        self.camera.pitch_deg = pitch;
        self.camera.clamp();
        self.render_dirty = true;
        self.status = format!(
            "Camera Yaw:{}° Pitch:{}° Zoom:{}%",
            self.camera.yaw_deg, self.camera.pitch_deg, self.camera.zoom_pct
        );
    }

    pub fn set_camera_zoom(&mut self, zoom_pct: i32) {
        self.camera.zoom_pct = zoom_pct;
        self.camera.clamp();
        self.render_dirty = true;
        self.status = format!("Camera Zoom: {}%", self.camera.zoom_pct);
    }

    pub fn set_light_azimuth(&mut self, az: i32, record_undo: bool) {
        if record_undo {
            self.push_undo();
        }
        self.light.azimuth_deg = az;
        self.light.clamp();
        self.render_dirty = true;
        self.status = format!(
            "Key Light Az:{}° El:{}°",
            self.light.azimuth_deg, self.light.elevation_deg
        );
    }

    pub fn set_light_elevation(&mut self, el: i32, record_undo: bool) {
        if record_undo {
            self.push_undo();
        }
        self.light.elevation_deg = el;
        self.light.clamp();
        self.render_dirty = true;
        self.status = format!(
            "Key Light Az:{}° El:{}°",
            self.light.azimuth_deg, self.light.elevation_deg
        );
    }

    pub fn set_grid_visible(&mut self, visible: bool) {
        self.grid_visible = visible;
        self.render_dirty = true;
        self.status = format!(
            "Studio floor grid: {}",
            if self.grid_visible { "ON" } else { "OFF" }
        );
    }

    pub fn set_show_handles(&mut self, show: bool) {
        self.show_handles = show;
        self.render_dirty = true;
        self.status = format!(
            "Joint handles: {}",
            if self.show_handles { "ON" } else { "OFF" }
        );
    }

    pub fn orbit_camera(&mut self, dyaw: i32, dpitch: i32, record_undo: bool) {
        if record_undo {
            self.push_undo();
        }
        self.camera.yaw_deg += dyaw;
        self.camera.pitch_deg += dpitch;
        self.camera.clamp();
        self.render_dirty = true;
        self.status = format!(
            "Camera Yaw:{}° Pitch:{}° Zoom:{}%",
            self.camera.yaw_deg, self.camera.pitch_deg, self.camera.zoom_pct
        );
    }

    pub fn adjust_zoom(&mut self, delta_pct: i32) {
        self.camera.zoom_pct += delta_pct;
        self.camera.clamp();
        self.render_dirty = true;
        self.status = format!("Camera Zoom: {}%", self.camera.zoom_pct);
    }

    pub fn apply_camera_preset(&mut self, preset: CameraPreset) {
        self.push_undo();
        self.camera = preset.state();
        self.render_dirty = true;
        self.status = format!("Camera preset: {}", preset.name());
    }

    pub fn adjust_light(&mut self, daz: i32, del: i32, record_undo: bool) {
        if record_undo {
            self.push_undo();
        }
        self.light.azimuth_deg += daz;
        self.light.elevation_deg += del;
        self.light.clamp();
        self.render_dirty = true;
        self.status = format!(
            "Key Light Az:{}° El:{}°",
            self.light.azimuth_deg, self.light.elevation_deg
        );
    }

    pub fn apply_light_preset(&mut self, preset: LightPreset) {
        self.push_undo();
        self.light = preset.state();
        self.render_dirty = true;
        self.status = format!("Key light: {}", preset.name());
    }

    pub fn set_display_mode(&mut self, mode: DisplayMode) {
        self.display_mode = mode;
        self.render_dirty = true;
        self.status = format!("Display mode: {}", mode.name());
    }

    pub fn toggle_grid(&mut self) {
        self.grid_visible = !self.grid_visible;
        self.render_dirty = true;
        self.status = format!(
            "Studio floor grid: {}",
            if self.grid_visible { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_handles(&mut self) {
        self.show_handles = !self.show_handles;
        self.render_dirty = true;
        self.status = format!(
            "Joint handles: {}",
            if self.show_handles { "ON" } else { "OFF" }
        );
    }

    // ========================================================================
    // Industry Format Exports & `.pose.json` Round-Trip
    // ========================================================================

    pub fn save_pose_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_POSE_PATH)
        } else {
            self.file_path.trim().into()
        };
        let payload = PoseFileData {
            pose_name: self.pose_name.clone(),
            pose: self.pose,
            camera: self.camera,
            light: self.light,
            display_mode: self.display_mode,
            grid_visible: self.grid_visible,
            show_handles: self.show_handles,
        };
        let json = serialize_pose_json(&payload);
        let bytes = json.as_bytes();
        fs.write_file(&path, bytes)?;
        self.status = format!("Saved {} ({} B)", path, bytes.len());
        Ok(bytes.len())
    }

    pub fn load_pose_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_POSE_PATH)
        } else {
            self.file_path.trim().into()
        };
        let raw = fs.read_file(&path, 256 * 1024)?;
        let text = core::str::from_utf8(&raw).map_err(|_| String::from("Invalid UTF-8 pose file"))?;
        let parsed = parse_pose_json(text)?;
        self.push_undo();
        self.pose = parsed.pose;
        self.pose_name = parsed.pose_name;
        self.active_preset = PosePreset::from_name_fuzzy(&self.pose_name);
        self.camera = parsed.camera;
        self.light = parsed.light;
        self.display_mode = parsed.display_mode;
        self.grid_visible = parsed.grid_visible;
        self.show_handles = parsed.show_handles;
        self.mark_dirty();
        self.status = format!("Loaded pose '{}' from {}", self.pose_name, path);
        Ok(())
    }

    /// Export clean studio reference PNG (`/home/pose_ref.png`) via `studio_io::encode_png`.
    pub fn export_png_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let vp_w = self.cached_img.width;
        let vp_h = self.cached_img.height;
        // Render a clean studio reference copy without interactive 2D pin handles cluttering the image
        let mut clean = RgbaImage::new(vp_w, vp_h, RgbaImage::pack(20, 24, 34, 255))
            .ok_or_else(|| String::from("Failed to allocate PNG surface"))?;
        let mut zbuf = alloc::vec![i32::MAX; (vp_w as usize) * (vp_h as usize)];
        let cam = CameraBasis::build(self.camera, vp_w as i32, vp_h as i32);
        let opts = RenderOptions {
            mode: self.display_mode,
            grid_visible: self.grid_visible,
            show_handles: false,
            selected_joint: self.selected_joint,
        };
        let _ = render_stage(&mut clean, &mut zbuf, &self.evaluated, &cam, self.light, opts);
        let png = export_pose_png(&clean);
        fs.write_file(DEFAULT_PNG_PATH, &png)?;
        self.status = format!("Exported PNG {} ({} B)", DEFAULT_PNG_PATH, png.len());
        Ok(png.len())
    }

    /// Export clean vector line-art SVG (`/home/pose_guide.svg`).
    pub fn export_svg_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<usize, String> {
        let cam = self.camera_basis();
        let svg = export_pose_svg(
            &self.evaluated,
            &cam,
            self.cached_img.width as i32,
            self.cached_img.height as i32,
            &self.pose_name,
            self.display_mode,
            self.grid_visible,
        );
        let bytes = svg.as_bytes();
        fs.write_file(DEFAULT_SVG_PATH, bytes)?;
        self.status = format!("Exported SVG {} ({} B)", DEFAULT_SVG_PATH, bytes.len());
        Ok(bytes.len())
    }
}
