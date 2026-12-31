//! ColorGrade Document & Grading Engine:
//! - Holds full-res source image, fitted preview source, cached graded preview + BGRX blit
//!   buffers (`<1ms` redraws!), live `ScopeBuffers`, active `GradeState`, optional `.cube`
//!   3D LUT, 24-level Undo/Redo history, and `FsBackend` industry format interop.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::SemanticLogger;
use studio_io::{decode_image, encode_png, FsBackend, RgbaImage};

use crate::grade::{apply_grade_to_image, bake_default_cube_lut, GradePipeline};
use crate::model::{
    parse_grade_json, serialize_grade_json, CubeLut, FocusField, GradeProjectMeta, GradeState,
    PresetId, PrimaryParam, ScopeMode, WheelId, CURVE_LABELS, CURVE_POINTS,
};
use crate::scopes::ScopeBuffers;
use crate::showcase::{generate_cinema_still, PREVIEW_H, PREVIEW_W};

pub const MAX_UNDO: usize = 24;
pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_LUT_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_JSON_BYTES: usize = 256 * 1024;

pub const DEFAULT_PNG_PATH: &str = "/home/graded_output.png";
pub const DEFAULT_CUBE_PATH: &str = "/home/grade_look.cube";
pub const DEFAULT_PROJ_PATH: &str = "/home/cinema_grade.grade.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveDrag {
    Wheel(WheelId),
    WheelLuma(WheelId),
    Primary(PrimaryParam),
    CurvePoint(usize),
    Wipe,
}

pub struct ColorGradeDoc {
    pub source_name: String,
    pub source_full: RgbaImage,
    pub preview_src: RgbaImage,
    pub preview_graded: RgbaImage,
    /// Pre-converted BGRX byte buffers (`[b, g, r, 0xFF]`) for instant `blit_opaque` redraws.
    pub preview_src_bgrx: Vec<u8>,
    pub preview_graded_bgrx: Vec<u8>,

    pub grade: GradeState,
    pub pipeline: GradePipeline,
    pub scopes: ScopeBuffers,

    pub active_lut: Option<CubeLut>,
    pub lut_enabled: bool,

    pub scope_mode: ScopeMode,
    pub selected_curve_pt: usize,
    pub wipe_enabled: bool,
    pub wipe_pct: i32,
    pub bypass: bool,

    pub file_path: String,
    pub focus: FocusField,
    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,

    pub hover_pixel: Option<(u32, u32, (u8, u8, u8))>,
    pub drag: Option<ActiveDrag>,
    drag_start_grade: Option<GradeState>,

    undo_stack: Vec<GradeState>,
    redo_stack: Vec<GradeState>,
}

impl ColorGradeDoc {
    /// Open with the rich preloaded Cinema Still showcase and **`Teal & Orange`** grade active,
    /// live RGB Parade & Histogram scopes (`ScopeMode::Dual`), and cached preview buffers.
    pub fn new() -> Self {
        let src = generate_cinema_still();
        let preview_src = src.clone();
        let preview_graded = RgbaImage {
            width: preview_src.width,
            height: preview_src.height,
            pixels: vec![0; preview_src.pixels.len()],
        };
        let mut preview_src_bgrx = vec![0u8; preview_src.pixels.len() * 4];
        rgba_to_bgrx(&preview_src, &mut preview_src_bgrx);
        let preview_graded_bgrx = vec![0u8; preview_src.pixels.len() * 4];

        let grade = GradeState::from_preset(PresetId::TealOrange);
        let pipeline = GradePipeline::compile(&grade);

        let mut doc = Self {
            source_name: String::from("Cinema Still (HDR)"),
            source_full: src,
            preview_src,
            preview_graded,
            preview_src_bgrx,
            preview_graded_bgrx,
            grade,
            pipeline,
            scopes: ScopeBuffers::new(),
            active_lut: None,
            lut_enabled: false,
            scope_mode: ScopeMode::Dual,
            selected_curve_pt: 2, // Midtone selected by default
            wipe_enabled: false,
            wipe_pct: 50,
            bypass: false,
            file_path: String::from(DEFAULT_PNG_PATH),
            focus: FocusField::None,
            dirty: false,
            status: String::from("Teal & Orange active | Cinema Still 420x236 | Drag wheels or press W for Wipe"),
            sem_log: SemanticLogger::new("colorgrade"),
            hover_pixel: None,
            drag: None,
            drag_start_grade: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.recompute_grade_and_scopes();
        doc
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn push_undo_snapshot(&mut self, snapshot: GradeState) {
        if self.undo_stack.last() == Some(&snapshot) {
            return;
        }
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snapshot);
        self.redo_stack.clear();
    }

    fn record_undo(&mut self) {
        let snap = self.grade.clone();
        self.push_undo_snapshot(snap);
    }

    pub fn begin_drag(&mut self, kind: ActiveDrag) {
        self.drag = Some(kind);
        self.focus = FocusField::None;
        if !matches!(kind, ActiveDrag::Wipe) {
            self.drag_start_grade = Some(self.grade.clone());
        } else {
            self.drag_start_grade = None;
        }
    }

    pub fn finish_drag(&mut self) -> bool {
        let was_dragging = self.drag.take().is_some();
        if let Some(start) = self.drag_start_grade.take() {
            if start != self.grade {
                self.push_undo_snapshot(start);
                self.dirty = true;
            }
        }
        was_dragging
    }

    /// Recompile grading pipeline, re-render cached preview framebuffer + BGRX buffer,
    /// and update RGB Parade / Histogram / Vectorscope live.
    pub fn recompute_grade_and_scopes(&mut self) {
        self.pipeline = GradePipeline::compile(&self.grade);
        let lut_ref = if self.lut_enabled {
            self.active_lut.as_ref()
        } else {
            None
        };
        apply_grade_to_image(
            &self.preview_src,
            &mut self.preview_graded,
            &self.pipeline,
            lut_ref,
            self.bypass,
        );
        rgba_to_bgrx(&self.preview_graded, &mut self.preview_graded_bgrx);
        self.scopes.compute_from_image(&self.preview_graded);
    }

    pub fn apply_preset(&mut self, id: PresetId) {
        self.record_undo();
        self.grade = GradeState::from_preset(id);
        self.bypass = false;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("Preset: {} applied", id.name());
    }

    pub fn reset_grade(&mut self) {
        self.record_undo();
        self.grade = GradeState::neutral();
        self.bypass = false;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = String::from("Grade reset to Neutral");
    }

    pub fn reset_wheel(&mut self, id: WheelId) {
        let cur = self.grade.wheel(id);
        if cur == crate::model::ColorWheel::ZERO {
            return;
        }
        self.record_undo();
        *self.grade.wheel_mut(id) = crate::model::ColorWheel::ZERO;
        self.grade.preset = None;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("{} wheel reset", id.title());
    }

    pub fn set_wheel_xy(&mut self, id: WheelId, x: i16, y: i16, record_undo: bool) {
        if record_undo {
            self.record_undo();
        }
        let w = self.grade.wheel_mut(id);
        w.x = x;
        w.y = y;
        w.clamp_in_circle();
        let nw = *w;
        self.grade.preset = None;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("{} ({:+}, {:+}) L:{:+}", id.title(), nw.x, nw.y, nw.luma);
    }

    pub fn nudge_wheel(&mut self, id: WheelId, dx: i16, dy: i16, dl: i16) {
        self.record_undo();
        let w = self.grade.wheel_mut(id);
        w.x = w.x.saturating_add(dx);
        w.y = w.y.saturating_add(dy);
        w.luma = w.luma.saturating_add(dl);
        w.clamp_in_circle();
        let nw = *w;
        self.grade.preset = None;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("{} ({:+}, {:+}) L:{:+}", id.title(), nw.x, nw.y, nw.luma);
    }

    pub fn set_wheel_luma(&mut self, id: WheelId, luma: i16, record_undo: bool) {
        if record_undo {
            self.record_undo();
        }
        let w = self.grade.wheel_mut(id);
        w.luma = luma.clamp(-50, 50);
        let nw = *w;
        self.grade.preset = None;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("{} Master Luma: {:+}", id.title(), nw.luma);
    }

    pub fn set_primary(&mut self, p: PrimaryParam, val: i16, record_undo: bool) {
        let clamped = val.clamp(-100, 100);
        if self.grade.primary(p) == clamped {
            return;
        }
        if record_undo {
            self.record_undo();
        }
        self.grade.set_primary(p, clamped);
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("{}: {:+}", p.label(), clamped);
    }

    pub fn nudge_primary(&mut self, p: PrimaryParam, delta: i16) {
        let next = self.grade.primary(p).saturating_add(delta).clamp(-100, 100);
        self.set_primary(p, next, true);
    }

    pub fn select_curve_point(&mut self, idx: usize) {
        if idx < CURVE_POINTS {
            self.selected_curve_pt = idx;
            self.status = format!(
                "Tone Curve {} ({:+})",
                CURVE_LABELS[idx], self.grade.curve[idx]
            );
        }
    }

    pub fn set_curve_point(&mut self, idx: usize, val: i16, record_undo: bool) {
        if idx >= CURVE_POINTS {
            return;
        }
        let clamped = val.clamp(-100, 100);
        if self.grade.curve[idx] == clamped {
            return;
        }
        if record_undo {
            self.record_undo();
        }
        self.selected_curve_pt = idx;
        self.grade.curve[idx] = clamped;
        self.grade.preset = None;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("Curve {}: {:+}", CURVE_LABELS[idx], clamped);
    }

    pub fn nudge_selected_curve(&mut self, delta: i16) {
        let idx = self.selected_curve_pt.min(CURVE_POINTS - 1);
        let next = self.grade.curve[idx].saturating_add(delta).clamp(-100, 100);
        self.set_curve_point(idx, next, true);
    }

    pub fn reset_curve(&mut self) {
        if self.grade.curve == [0; CURVE_POINTS] {
            return;
        }
        self.record_undo();
        self.grade.curve = [0; CURVE_POINTS];
        self.grade.preset = None;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = String::from("Tone Curve reset flat");
    }

    pub fn toggle_wipe(&mut self) {
        self.wipe_enabled = !self.wipe_enabled;
        self.status = if self.wipe_enabled {
            format!("Before/After Wipe ON ({}%)", self.wipe_pct)
        } else {
            String::from("Before/After Wipe OFF")
        };
    }

    pub fn set_wipe_pct(&mut self, pct: i32) {
        self.wipe_pct = pct.clamp(5, 95);
        self.wipe_enabled = true;
        self.status = format!("Before/After Wipe: {}%", self.wipe_pct);
    }

    pub fn toggle_bypass(&mut self) {
        self.bypass = !self.bypass;
        self.recompute_grade_and_scopes();
        self.status = if self.bypass {
            String::from("Grade BYPASSED (original signal)")
        } else {
            format!("Grade ACTIVE ({})", self.grade.preset_label())
        };
    }

    pub fn toggle_lut(&mut self) {
        if self.active_lut.is_none() {
            // If no external LUT is loaded yet, bake current grade into a live LUT snapshot or notify
            self.status = String::from("No .cube LUT loaded — use Import .cube first");
            return;
        }
        self.lut_enabled = !self.lut_enabled;
        self.recompute_grade_and_scopes();
        let title = self
            .active_lut
            .as_ref()
            .map(|l| l.title.as_str())
            .unwrap_or("LUT");
        self.status = if self.lut_enabled {
            format!("3D LUT ON: {title}")
        } else {
            format!("3D LUT OFF: {title}")
        };
    }

    pub fn set_scope_mode(&mut self, mode: ScopeMode) {
        self.scope_mode = mode;
        self.status = format!("Scope: {}", mode.full_name());
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        self.redo_stack.push(self.grade.clone());
        self.grade = prev;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("Undo ({} left)", self.undo_stack.len());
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
        self.undo_stack.push(self.grade.clone());
        self.grade = next;
        self.dirty = true;
        self.recompute_grade_and_scopes();
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    pub fn reload_showcase(&mut self) {
        let src = generate_cinema_still();
        self.install_source_image(src, String::from("Cinema Still (HDR)"));
        self.grade = GradeState::from_preset(PresetId::TealOrange);
        self.bypass = false;
        self.wipe_enabled = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.recompute_grade_and_scopes();
        self.status = String::from("Reloaded Cinema Still showcase (Teal & Orange)");
    }

    fn install_source_image(&mut self, full: RgbaImage, name: String) {
        let preview = fit_preview_image(&full, PREVIEW_W, PREVIEW_H);
        self.source_name = name;
        self.source_full = full;
        self.preview_src = preview;
        self.preview_graded = RgbaImage {
            width: self.preview_src.width,
            height: self.preview_src.height,
            pixels: vec![0; self.preview_src.pixels.len()],
        };
        self.preview_src_bgrx.resize(self.preview_src.pixels.len() * 4, 0);
        self.preview_graded_bgrx.resize(self.preview_src.pixels.len() * 4, 0);
        rgba_to_bgrx(&self.preview_src, &mut self.preview_src_bgrx);
        self.recompute_grade_and_scopes();
    }

    // ========================================================================
    // Industry Format Interop via `FsBackend` (PNG/BMP/PPM/JPEG, .cube, .grade.json)
    // ========================================================================

    pub fn resolve_path_with_ext(&self, ext: &str, default_path: &str) -> String {
        let p = self.file_path.trim();
        if p.is_empty() {
            return String::from(default_path);
        }
        if ends_with_ci(p, ext) {
            return String::from(p);
        }
        // If user entered a custom stem without matching ext, keep default_path for unrelated ext
        if p == DEFAULT_PNG_PATH || p == DEFAULT_CUBE_PATH || p == DEFAULT_PROJ_PATH {
            return String::from(default_path);
        }
        if let Some(dot) = p.rfind('.') {
            let slash = p.rfind('/').unwrap_or(0);
            if dot > slash {
                return format!("{}{}", &p[..dot], ext);
            }
        }
        format!("{p}{ext}")
    }

    /// Import a real PNG/BMP/PPM/JPEG image from `file_path` (or scan `/home` for first image).
    pub fn open_image_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let candidate = self.file_path.trim();
        let target_path = if !candidate.is_empty() && is_image_ext(candidate) {
            String::from(candidate)
        } else {
            find_first_with_ext(fs, "/home", &is_image_ext)
                .ok_or_else(|| String::from("No PNG/BMP/PPM/JPEG found in /home"))?
        };
        let bytes = fs.read_file(&target_path, MAX_IMAGE_BYTES)?;
        let img = decode_image(&bytes)?;
        let dims = (img.width, img.height);
        let short = target_path.rsplit('/').next().unwrap_or(&target_path);
        self.install_source_image(img, String::from(short));
        self.file_path = target_path.clone();
        self.status = format!("Loaded {short} ({}x{})", dims.0, dims.1);
        Ok(())
    }

    /// Export full-resolution graded RGBA PNG (defaults to `/home/graded_output.png`).
    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let out_path = self.resolve_path_with_ext(".png", DEFAULT_PNG_PATH);
        let mut full_out = RgbaImage {
            width: self.source_full.width,
            height: self.source_full.height,
            pixels: vec![0; self.source_full.pixels.len()],
        };
        let lut_ref = if self.lut_enabled {
            self.active_lut.as_ref()
        } else {
            None
        };
        apply_grade_to_image(
            &self.source_full,
            &mut full_out,
            &self.pipeline,
            lut_ref,
            self.bypass,
        );
        let png_bytes = encode_png(&full_out);
        fs.write_file(&out_path, &png_bytes)?;
        self.status = format!(
            "Exported {}x{} PNG ({} B) -> {}",
            full_out.width,
            full_out.height,
            png_bytes.len(),
            out_path
        );
        Ok(out_path)
    }

    /// Export a standard `17x17x17` (`4,913` triplets) Adobe/DaVinci `.cube` 3D LUT.
    pub fn export_cube_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let out_path = self.resolve_path_with_ext(".cube", DEFAULT_CUBE_PATH);
        let lut_ref = if self.lut_enabled {
            self.active_lut.as_ref()
        } else {
            None
        };
        let cube = bake_default_cube_lut(&self.grade, lut_ref);
        let text = cube.to_cube_string();
        fs.write_file(&out_path, text.as_bytes())?;
        self.status = format!(
            "Exported {}^3 .cube LUT ({} entries) -> {}",
            cube.size,
            cube.data.len(),
            out_path
        );
        Ok(out_path)
    }

    /// Import an Adobe/DaVinci `.cube` 3D LUT from `file_path` (or first `.cube` in `/home`).
    pub fn import_cube_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let candidate = self.file_path.trim();
        let target_path = if !candidate.is_empty() && ends_with_ci(candidate, ".cube") {
            String::from(candidate)
        } else if fs.read_file(DEFAULT_CUBE_PATH, 32).is_ok() {
            String::from(DEFAULT_CUBE_PATH)
        } else {
            find_first_with_ext(fs, "/home", &|p| ends_with_ci(p, ".cube"))
                .ok_or_else(|| String::from("No .cube LUT found in /home (export one first)"))?
        };
        let bytes = fs.read_file(&target_path, MAX_LUT_BYTES)?;
        let text = core::str::from_utf8(&bytes)
            .map_err(|_| String::from(".cube file is not valid UTF-8"))?;
        let lut = CubeLut::parse_cube(text)?;
        let sz = lut.size;
        let title = lut.title.clone();
        self.active_lut = Some(lut);
        self.lut_enabled = true;
        self.recompute_grade_and_scopes();
        self.status = format!("Loaded {sz}^3 .cube LUT '{title}' from {target_path}");
        Ok(())
    }

    /// Save `.grade.json` project state.
    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let out_path = self.resolve_path_with_ext(".grade.json", DEFAULT_PROJ_PATH);
        let meta = GradeProjectMeta {
            grade: self.grade.clone(),
            wipe_enabled: self.wipe_enabled,
            wipe_pct: self.wipe_pct,
            bypass: self.bypass,
            scope_mode: self.scope_mode,
            lut_enabled: self.lut_enabled,
        };
        let json = serialize_grade_json(&meta);
        fs.write_file(&out_path, json.as_bytes())?;
        self.dirty = false;
        self.status = format!("Saved project -> {out_path}");
        Ok(out_path)
    }

    /// Load `.grade.json` project state.
    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let target_path = self.resolve_path_with_ext(".grade.json", DEFAULT_PROJ_PATH);
        let bytes = fs.read_file(&target_path, MAX_JSON_BYTES)?;
        let text = core::str::from_utf8(&bytes)
            .map_err(|_| String::from(".grade.json is not valid UTF-8"))?;
        let meta = parse_grade_json(text)?;
        self.record_undo();
        self.grade = meta.grade;
        self.wipe_enabled = meta.wipe_enabled;
        self.wipe_pct = meta.wipe_pct;
        self.bypass = meta.bypass;
        self.scope_mode = meta.scope_mode;
        self.lut_enabled = meta.lut_enabled && self.active_lut.is_some();
        self.dirty = false;
        self.recompute_grade_and_scopes();
        self.status = format!("Loaded project <- {target_path}");
        Ok(())
    }
}

/// Convert `RgbaImage` (`0xAARRGGBB`) into opaque BGRX byte buffer `[b, g, r, 0xFF]` for fast blit.
pub fn rgba_to_bgrx(img: &RgbaImage, out: &mut [u8]) {
    let n = img.pixels.len().min(out.len() / 4);
    for i in 0..n {
        let px = img.pixels[i];
        let o = i * 4;
        out[o] = (px & 0xFF) as u8;
        out[o + 1] = ((px >> 8) & 0xFF) as u8;
        out[o + 2] = ((px >> 16) & 0xFF) as u8;
        out[o + 3] = 0xFF;
    }
}

/// Pure-integer aspect-preserving fit downscale into `<= max_w x max_h` for snappy preview.
pub fn fit_preview_image(src: &RgbaImage, max_w: u32, max_h: u32) -> RgbaImage {
    if src.width <= max_w && src.height <= max_h {
        return src.clone();
    }
    let sw = src.width as u64;
    let sh = src.height as u64;
    let mw = max_w as u64;
    let mh = max_h as u64;
    let (dw, dh) = if sw * mh >= sh * mw {
        (max_w, ((sh * mw) / sw).max(1) as u32)
    } else {
        (((sw * mh) / sh).max(1) as u32, max_h)
    };
    let mut dst = RgbaImage::new(dw, dh, RgbaImage::pack(0, 0, 0, 255))
        .expect("fitted preview dims valid");
    // Pure integer bilinear / box sampling
    for y in 0..dh {
        let sy0 = ((y as u64 * sh) / dh as u64) as u32;
        let sy1 = (((y as u64 + 1) * sh) / dh as u64).max(sy0 as u64 + 1).min(sh) as u32;
        for x in 0..dw {
            let sx0 = ((x as u64 * sw) / dw as u64) as u32;
            let sx1 = (((x as u64 + 1) * sw) / dw as u64).max(sx0 as u64 + 1).min(sw) as u32;
            let mut sr: u32 = 0;
            let mut sg: u32 = 0;
            let mut sb: u32 = 0;
            let mut cnt: u32 = 0;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let (r, g, b, _) = RgbaImage::unpack(src.get(sx, sy));
                    sr += r as u32;
                    sg += g as u32;
                    sb += b as u32;
                    cnt += 1;
                }
            }
            let c = cnt.max(1);
            dst.set(x, y, RgbaImage::pack((sr / c) as u8, (sg / c) as u8, (sb / c) as u8, 255));
        }
    }
    dst
}

fn ends_with_ci(s: &str, suffix: &str) -> bool {
    if s.len() < suffix.len() {
        return false;
    }
    let tail = &s[s.len() - suffix.len()..];
    tail.eq_ignore_ascii_case(suffix)
}

fn is_image_ext(path: &str) -> bool {
    ends_with_ci(path, ".png")
        || ends_with_ci(path, ".bmp")
        || ends_with_ci(path, ".ppm")
        || ends_with_ci(path, ".jpg")
        || ends_with_ci(path, ".jpeg")
}

fn find_first_with_ext(
    fs: &dyn FsBackend,
    dir: &str,
    pred: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let entries = fs.list_dir(dir).ok()?;
    for e in entries {
        if !e.is_dir && pred(&e.name) {
            return Some(format!("{}/{}", dir.trim_end_matches('/'), e.name));
        }
    }
    None
}
