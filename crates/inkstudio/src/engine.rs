//! InkStudio Pro — Pure-integer illustration & manga brush engine:
//! 6 brushes (G-Pen, Soft Airbrush, Flat Marker, Watercolor, Screentone, Eraser),
//! moving-average Stroke Stabilizer (0..5), Vertical/Radial Symmetry Ruler,
//! 4 multi-blend layers, 16-level RLE undo/redo, cached compositing, and semantic CLI commands.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::{FsBackend, RgbaImage};

use crate::export::{
    export_bmp_file, export_pdf_file, export_png_file, export_svg_file, import_image_resized,
    parse_ink_json, serialize_ink_json, InkProjectSnapshot, DEFAULT_BMP_PATH, DEFAULT_PDF_PATH,
    DEFAULT_PNG_PATH, DEFAULT_PROJECT_PATH, DEFAULT_SVG_PATH,
};

pub fn now_ms() -> u64 {
    #[cfg(target_os = "none")]
    {
        userlib::syscall::clock_ns() / 1_000_000
    }
    #[cfg(not(target_os = "none"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }
}
use crate::model::{
    alpha_over, composite_layers_into, div255, next_layer_opacity, rle_decode, rle_encode,
    BlendMode, BrushKind, FocusField, Layer, PanelPreset, ScreentonePattern, Swatch, SymmetryMode,
    CANVAS_H, CANVAS_LEN, CANVAS_W, DEFAULT_PALETTE, LAYER_COLOR, LAYER_COUNT, LAYER_INK,
    LAYER_PAPER, LAYER_SKETCH, MAX_BRUSH_OPACITY, MAX_BRUSH_SIZE, MAX_STABILIZER,
    MIN_BRUSH_OPACITY, MIN_BRUSH_SIZE, PALETTE_SLOTS, PAPER_WARM, TRANSPARENT,
};
use crate::showcase::build_skyward_showcase;

pub const MAX_UNDO: usize = 16;

#[derive(Debug, Clone)]
struct LayerMetaRle {
    visible: bool,
    opacity: u8,
    blend: BlendMode,
    rle: Vec<(u32, u32)>,
}

#[derive(Debug, Clone)]
enum UndoEntry {
    SingleLayer {
        layer_idx: usize,
        rle: Vec<(u32, u32)>,
    },
    FullDoc {
        layers: [LayerMetaRle; LAYER_COUNT],
        panel_preset: PanelPreset,
        flipped_h: bool,
    },
}

#[derive(Debug, Clone)]
pub struct ActiveStroke {
    pub raw_window: Vec<(i32, i32)>,
    pub last_pt: (i32, i32),
    pub step_count: u32,
    pub use_bg: bool,
}

pub struct InkDocument {
    pub title: String,
    pub layers: [Layer; LAYER_COUNT],
    pub active_layer: usize,
    pub panel_preset: PanelPreset,

    pub brush: BrushKind,
    pub brush_size: u8,
    pub brush_opacity: u8,
    pub stabilizer: u8,
    pub symmetry: SymmetryMode,
    pub tone_pattern: ScreentonePattern,

    pub palette: [Swatch; PALETTE_SLOTS],
    pub fg_idx: usize,
    pub fg_color: u32,
    pub bg_color: u32,
    pub flipped_h: bool,

    pub active_stroke: Option<ActiveStroke>,
    pub cursor_px: (i32, i32),
    pub focus: FocusField,
    pub file_path: String,
    pub status: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoEntry>,
    redo_stack: Vec<UndoEntry>,

    composite_cache: Vec<u32>,
    composite_dirty: bool,
}

impl InkDocument {
    pub fn new() -> Self {
        let layers = build_skyward_showcase();
        let mut doc = Self {
            title: String::from("Skyward Ch.01"),
            layers,
            active_layer: LAYER_INK,
            panel_preset: PanelPreset::Action3Panel,
            brush: BrushKind::GPen,
            brush_size: 4,
            brush_opacity: 100,
            stabilizer: 2,
            symmetry: SymmetryMode::Off,
            tone_pattern: ScreentonePattern::Dot40,
            palette: DEFAULT_PALETTE,
            fg_idx: 0,
            fg_color: DEFAULT_PALETTE[0].to_argb(),
            bg_color: DEFAULT_PALETTE[3].to_argb(),
            flipped_h: false,
            active_stroke: None,
            cursor_px: (200, 160),
            focus: FocusField::None,
            file_path: String::from(DEFAULT_PROJECT_PATH),
            status: String::from("Loaded Skyward Ch.01 (4 layers, Action 3-Panel)"),
            dirty: false,
            sem_log: SemanticLogger::new("inkstudio"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            composite_cache: vec![PAPER_WARM; CANVAS_LEN],
            composite_dirty: true,
        };
        doc.ensure_composite();
        doc.sem_log.record(
            now_ms(),
            NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "inkstudio",
            &format!(
                "title={} layers={} panel={}",
                doc.title,
                LAYER_COUNT,
                doc.panel_preset.id_str()
            ),
        );
        doc
    }

    pub fn ensure_composite(&mut self) -> &[u32] {
        if self.composite_dirty {
            composite_layers_into(&self.layers, self.panel_preset, &mut self.composite_cache);
            self.composite_dirty = false;
        }
        &self.composite_cache
    }

    pub fn composite_pixels(&mut self) -> &[u32] {
        self.ensure_composite()
    }

    pub fn composite_image(&mut self) -> RgbaImage {
        let px = self.ensure_composite().to_vec();
        RgbaImage {
            width: CANVAS_W as u32,
            height: CANVAS_H as u32,
            pixels: px,
        }
    }

    #[cfg(test)]
    pub fn is_composite_cached(&self) -> bool {
        !self.composite_dirty
    }

    pub fn mark_dirty(&mut self) {
        self.composite_dirty = true;
        self.dirty = true;
    }

    // ========================================================================
    // Undo / Redo (16-level RLE stack)
    // ========================================================================

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    fn capture_single_layer(&self, layer_idx: usize) -> UndoEntry {
        UndoEntry::SingleLayer {
            layer_idx,
            rle: rle_encode(&self.layers[layer_idx].pixels),
        }
    }

    fn capture_full_doc(&self) -> UndoEntry {
        let arr: [LayerMetaRle; LAYER_COUNT] = core::array::from_fn(|i| LayerMetaRle {
            visible: self.layers[i].visible,
            opacity: self.layers[i].opacity,
            blend: self.layers[i].blend,
            rle: rle_encode(&self.layers[i].pixels),
        });
        UndoEntry::FullDoc {
            layers: arr,
            panel_preset: self.panel_preset,
            flipped_h: self.flipped_h,
        }
    }

    fn push_undo_entry(&mut self, entry: UndoEntry) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(entry);
        self.redo_stack.clear();
    }

    fn apply_entry(&mut self, entry: UndoEntry) -> UndoEntry {
        match entry {
            UndoEntry::SingleLayer { layer_idx, rle } => {
                let current = self.capture_single_layer(layer_idx);
                self.layers[layer_idx].pixels = rle_decode(&rle, CANVAS_LEN);
                current
            }
            UndoEntry::FullDoc {
                layers,
                panel_preset,
                flipped_h,
            } => {
                let current = self.capture_full_doc();
                for (i, snap) in layers.into_iter().enumerate() {
                    self.layers[i].visible = snap.visible;
                    self.layers[i].opacity = snap.opacity;
                    self.layers[i].blend = snap.blend;
                    self.layers[i].pixels = rle_decode(&snap.rle, CANVAS_LEN);
                }
                self.panel_preset = panel_preset;
                self.flipped_h = flipped_h;
                current
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            self.status = String::from("Nothing to undo");
            return false;
        };
        let redo_entry = self.apply_entry(entry);
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(redo_entry);
        self.mark_dirty();
        self.status = format!("Undo ({}/{} left)", self.undo_stack.len(), MAX_UNDO);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let undo_entry = self.apply_entry(entry);
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(undo_entry);
        self.mark_dirty();
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Document, Layer, Brush, Symmetry, Panel Controls
    // ========================================================================

    pub fn new_blank_page(&mut self) {
        let snap = self.capture_full_doc();
        self.push_undo_entry(snap);
        self.title = String::from("Untitled Page");
        self.layers[LAYER_PAPER].clear(PAPER_WARM);
        self.layers[LAYER_PAPER].visible = true;
        self.layers[LAYER_PAPER].opacity = 100;
        self.layers[LAYER_PAPER].blend = BlendMode::Normal;

        self.layers[LAYER_SKETCH].clear(TRANSPARENT);
        self.layers[LAYER_SKETCH].visible = true;
        self.layers[LAYER_SKETCH].opacity = 50;
        self.layers[LAYER_SKETCH].blend = BlendMode::Multiply;

        self.layers[LAYER_COLOR].clear(TRANSPARENT);
        self.layers[LAYER_COLOR].visible = true;
        self.layers[LAYER_COLOR].opacity = 100;
        self.layers[LAYER_COLOR].blend = BlendMode::Normal;

        self.layers[LAYER_INK].clear(TRANSPARENT);
        self.layers[LAYER_INK].visible = true;
        self.layers[LAYER_INK].opacity = 100;
        self.layers[LAYER_INK].blend = BlendMode::Normal;

        self.active_layer = LAYER_INK;
        self.panel_preset = PanelPreset::SinglePage;
        self.flipped_h = false;
        self.mark_dirty();
        self.status = String::from("New blank 400x320 manga page");
    }

    pub fn reload_showcase(&mut self) {
        let snap = self.capture_full_doc();
        self.push_undo_entry(snap);
        self.title = String::from("Skyward Ch.01");
        self.layers = build_skyward_showcase();
        self.active_layer = LAYER_INK;
        self.panel_preset = PanelPreset::Action3Panel;
        self.flipped_h = false;
        self.mark_dirty();
        self.status = String::from("Reloaded Skyward Ch.01 showcase");
    }

    pub fn clear_active_layer(&mut self) {
        let snap = self.capture_single_layer(self.active_layer);
        self.push_undo_entry(snap);
        let fill = if self.active_layer == LAYER_PAPER {
            PAPER_WARM
        } else {
            TRANSPARENT
        };
        self.layers[self.active_layer].clear(fill);
        self.mark_dirty();
        self.status = format!("Cleared layer: {}", self.layers[self.active_layer].name);
    }

    pub fn flip_canvas_horizontal(&mut self) {
        let snap = self.capture_full_doc();
        self.push_undo_entry(snap);
        for layer in &mut self.layers {
            layer.flip_horizontal();
        }
        self.flipped_h = !self.flipped_h;
        self.mark_dirty();
        self.status = if self.flipped_h {
            String::from("Canvas Flipped Horizontal (H)")
        } else {
            String::from("Canvas Restored Normal Orientation (H)")
        };
    }

    pub fn set_brush(&mut self, brush: BrushKind) {
        self.brush = brush;
        self.focus = FocusField::None;
        self.status = format!("Brush: {} ({})", brush.name(), brush.shortcut());
    }

    pub fn set_brush_size(&mut self, size: u8) {
        self.brush_size = size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
        self.status = format!("Brush Size: {} px", self.brush_size);
    }

    pub fn adjust_brush_size(&mut self, delta: i32) {
        let next = (self.brush_size as i32 + delta).clamp(MIN_BRUSH_SIZE as i32, MAX_BRUSH_SIZE as i32) as u8;
        self.set_brush_size(next);
    }

    pub fn set_brush_opacity(&mut self, opacity: u8) {
        self.brush_opacity = opacity.clamp(MIN_BRUSH_OPACITY, MAX_BRUSH_OPACITY);
        self.status = format!("Brush Opacity: {}%", self.brush_opacity);
    }

    pub fn adjust_brush_opacity(&mut self, delta: i32) {
        let next = (self.brush_opacity as i32 + delta)
            .clamp(MIN_BRUSH_OPACITY as i32, MAX_BRUSH_OPACITY as i32) as u8;
        self.set_brush_opacity(next);
    }

    pub fn set_stabilizer(&mut self, level: u8) {
        self.stabilizer = level.min(MAX_STABILIZER);
        self.status = format!("Stroke Stabilizer: {}/{}", self.stabilizer, MAX_STABILIZER);
    }

    pub fn set_symmetry(&mut self, mode: SymmetryMode) {
        self.symmetry = mode;
        self.status = format!("Symmetry Ruler: {}", mode.name());
    }

    pub fn cycle_tone_pattern(&mut self) {
        self.tone_pattern = self.tone_pattern.next();
        self.status = format!("Screentone Pattern: {}", self.tone_pattern.label());
    }

    pub fn set_swatch(&mut self, idx: usize) {
        if idx < PALETTE_SLOTS {
            self.fg_idx = idx;
            self.fg_color = self.palette[idx].to_argb();
            self.status = format!(
                "Color: {} (#{})",
                self.palette[idx].name,
                self.palette[idx].hex_string()
            );
        }
    }

    pub fn set_bg_swatch(&mut self, idx: usize) {
        if idx < PALETTE_SLOTS {
            self.bg_color = self.palette[idx].to_argb();
            self.status = format!(
                "Secondary Color: {} (#{})",
                self.palette[idx].name,
                self.palette[idx].hex_string()
            );
        }
    }

    pub fn swap_fg_bg(&mut self) {
        core::mem::swap(&mut self.fg_color, &mut self.bg_color);
        if let Some(pos) = self.palette.iter().position(|s| s.to_argb() == self.fg_color) {
            self.fg_idx = pos;
        }
        self.status = String::from("Swapped primary & secondary color");
    }

    pub fn set_panel_preset(&mut self, preset: PanelPreset) {
        if self.panel_preset != preset {
            let snap = self.capture_full_doc();
            self.push_undo_entry(snap);
            self.panel_preset = preset;
            self.mark_dirty();
        }
        self.status = format!("Manga Panel Layout: {}", preset.name());
    }

    pub fn select_layer(&mut self, idx: usize) {
        if idx < LAYER_COUNT {
            self.active_layer = idx;
            self.status = format!(
                "Active Layer: {} ({}, {}%)",
                self.layers[idx].name,
                self.layers[idx].blend.name(),
                self.layers[idx].opacity
            );
        }
    }

    pub fn toggle_layer_visible(&mut self, idx: usize) {
        if idx < LAYER_COUNT {
            self.layers[idx].visible = !self.layers[idx].visible;
            self.mark_dirty();
            self.status = format!(
                "Layer {} {}",
                self.layers[idx].name,
                if self.layers[idx].visible { "shown" } else { "hidden" }
            );
        }
    }

    pub fn cycle_layer_blend(&mut self, idx: usize) {
        if idx < LAYER_COUNT {
            self.layers[idx].blend = self.layers[idx].blend.next();
            self.mark_dirty();
            self.status = format!(
                "Layer {} blend: {}",
                self.layers[idx].name,
                self.layers[idx].blend.name()
            );
        }
    }

    pub fn cycle_layer_opacity(&mut self, idx: usize) {
        if idx < LAYER_COUNT {
            self.layers[idx].opacity = next_layer_opacity(self.layers[idx].opacity);
            self.mark_dirty();
            self.status = format!(
                "Layer {} opacity: {}%",
                self.layers[idx].name, self.layers[idx].opacity
            );
        }
    }

    pub fn set_layer_visible(&mut self, idx: usize, visible: bool) {
        if idx < LAYER_COUNT {
            self.layers[idx].visible = visible;
            self.mark_dirty();
            self.status = format!(
                "Layer {} {}",
                self.layers[idx].name,
                if visible { "shown" } else { "hidden" }
            );
        }
    }

    pub fn set_layer_blend(&mut self, idx: usize, blend: BlendMode) {
        if idx < LAYER_COUNT {
            self.layers[idx].blend = blend;
            self.mark_dirty();
            self.status = format!("Layer {} blend: {}", self.layers[idx].name, blend.name());
        }
    }

    pub fn set_layer_opacity(&mut self, idx: usize, opacity: u8) {
        if idx < LAYER_COUNT {
            let clamped = opacity.clamp(25, 100);
            self.layers[idx].opacity = clamped;
            self.mark_dirty();
            self.status = format!("Layer {} opacity: {}%", self.layers[idx].name, clamped);
        }
    }

    // ========================================================================
    // Pure-Integer 6-Brush Painting + Stabilizer + Symmetry Engine
    // ========================================================================

    pub fn symmetry_points(&self, x: i32, y: i32) -> Vec<(i32, i32)> {
        let mx = (CANVAS_W as i32 - 1) - x;
        let my = (CANVAS_H as i32 - 1) - y;
        match self.symmetry {
            SymmetryMode::Off => vec![(x, y)],
            SymmetryMode::VerticalMirror => vec![(x, y), (mx, y)],
            SymmetryMode::Radial4Way => vec![(x, y), (mx, y), (x, my), (mx, my)],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_single_dab(
        layer: &mut Layer,
        cx: i32,
        cy: i32,
        brush: BrushKind,
        size: u8,
        opacity_pct: u8,
        color: u32,
        tone: ScreentonePattern,
        taper_pct: u32,
    ) {
        let (cr, cg, cb, _) = RgbaImage::unpack(color);
        let op = opacity_pct as u32;

        match brush {
            BrushKind::GPen => {
                // Sharp anti-aliased tapered ink nib
                let hr = ((size as u32 * taper_pct + 50) / 100).max(1) as i32;
                let box_r = (hr + 2) / 2;
                let outer2 = (hr + 1) * (hr + 1);
                let inner2 = (hr - 1).max(0) * (hr - 1).max(0);
                let span = (outer2 - inner2).max(1) as u32;
                for oy in -box_r..=box_r {
                    let py = cy + oy;
                    if py < 0 || py >= CANVAS_H as i32 {
                        continue;
                    }
                    for ox in -box_r..=box_r {
                        let px = cx + ox;
                        if px < 0 || px >= CANVAS_W as i32 {
                            continue;
                        }
                        let d2 = (ox * 2) * (ox * 2) + (oy * 2) * (oy * 2);
                        let cov = if d2 <= inner2 {
                            255u32
                        } else if d2 < outer2 {
                            ((outer2 - d2) as u32 * 255) / span
                        } else {
                            continue;
                        };
                        let a = ((cov * op + 50) / 100).min(255) as u8;
                        let idx = (py as usize) * CANVAS_W + (px as usize);
                        layer.pixels[idx] = alpha_over(layer.pixels[idx], cr, cg, cb, a);
                    }
                }
            }
            BrushKind::Airbrush => {
                // Soft radial quadratic alpha falloff plume
                let r = (size as i32 + 2).min(26);
                let r2 = (r * r).max(1);
                for oy in -r..=r {
                    let py = cy + oy;
                    if py < 0 || py >= CANVAS_H as i32 {
                        continue;
                    }
                    for ox in -r..=r {
                        let px = cx + ox;
                        if px < 0 || px >= CANVAS_W as i32 {
                            continue;
                        }
                        let d2 = ox * ox + oy * oy;
                        if d2 >= r2 {
                            continue;
                        }
                        let lin = ((r2 - d2) as u32 * 255) / (r2 as u32);
                        let falloff = div255(lin * lin);
                        let a = ((falloff * op * 42) / 10_000).min(255) as u8;
                        if a == 0 {
                            continue;
                        }
                        let idx = (py as usize) * CANVAS_W + (px as usize);
                        layer.pixels[idx] = alpha_over(layer.pixels[idx], cr, cg, cb, a);
                    }
                }
            }
            BrushKind::Marker => {
                // Chisel/Copic-style angled flat translucent nib (~31 deg rotation)
                let r = (size as i32).max(2);
                let maj = r * 6;
                let min = (r * 2).max(4);
                let box_r = r + 2;
                let base_a = ((op * 115) / 100).min(180) as u8;
                for oy in -box_r..=box_r {
                    let py = cy + oy;
                    if py < 0 || py >= CANVAS_H as i32 {
                        continue;
                    }
                    for ox in -box_r..=box_r {
                        let px = cx + ox;
                        if px < 0 || px >= CANVAS_W as i32 {
                            continue;
                        }
                        let u = (ox * 5 + oy * 3).abs();
                        let v = (-ox * 3 + oy * 5).abs();
                        if u > maj || v > min {
                            continue;
                        }
                        // Crisp chisel interior with slight feathered cap on ends
                        let edge = if u > maj - 4 || v > min - 2 {
                            (base_a as u32 * 65 / 100) as u8
                        } else {
                            base_a
                        };
                        let idx = (py as usize) * CANVAS_W + (px as usize);
                        let dst = layer.pixels[idx];
                        let (_, _, _, da) = RgbaImage::unpack(dst);
                        // Gentle Copic translucent overlap: modulate buildup so flat marker feels lush
                        let a = if da > 160 { (edge / 2).max(8) } else { edge };
                        layer.pixels[idx] = alpha_over(dst, cr, cg, cb, a);
                    }
                }
            }
            BrushKind::Watercolor => {
                // Wet blend edge: samples existing center pigment + pooling edge ring
                let r = (size as i32 + 2).min(26);
                let r2 = (r * r).max(1);
                let (mut wr, mut wg, mut wb) = (cr, cg, cb);
                let under = layer.get(cx, cy);
                let (ur, ug, ub, ua) = RgbaImage::unpack(under);
                if ua > 24 {
                    // Wet-on-wet pigment pickup (75% brush, 25% existing wet pigment)
                    wr = ((cr as u32 * 3 + ur as u32) / 4) as u8;
                    wg = ((cg as u32 * 3 + ug as u32) / 4) as u8;
                    wb = ((cb as u32 * 3 + ub as u32) / 4) as u8;
                }
                let ring_r = ((wr as u32 * 90) / 100) as u8;
                let ring_g = ((wg as u32 * 90) / 100) as u8;
                let ring_b = ((wb as u32 * 90) / 100) as u8;

                for oy in -r..=r {
                    let py = cy + oy;
                    if py < 0 || py >= CANVAS_H as i32 {
                        continue;
                    }
                    for ox in -r..=r {
                        let px = cx + ox;
                        if px < 0 || px >= CANVAS_W as i32 {
                            continue;
                        }
                        let d2 = ox * ox + oy * oy;
                        if d2 >= r2 {
                            continue;
                        }
                        let ratio = (d2 as u32 * 100) / (r2 as u32);
                        let (pr, pg, pb, weight) = if ratio < 55 {
                            (wr, wg, wb, 34u32)
                        } else if ratio < 88 {
                            // Subtle darker wet-edge pigment ring
                            (ring_r, ring_g, ring_b, 58u32)
                        } else {
                            let edge_fall = ((100 - ratio) * 52) / 12;
                            (ring_r, ring_g, ring_b, edge_fall)
                        };
                        let a = ((weight * op) / 100).min(255) as u8;
                        if a == 0 {
                            continue;
                        }
                        let idx = (py as usize) * CANVAS_W + (px as usize);
                        layer.pixels[idx] = alpha_over(layer.pixels[idx], pr, pg, pb, a);
                    }
                }
            }
            BrushKind::Screentone => {
                // Crisp comic halftone dot / diagonal line shading mask
                let r = (size as i32).max(2);
                let r2 = r * r;
                let a = ((op * 235) / 100).min(255) as u8;
                for oy in -r..=r {
                    let py = cy + oy;
                    if py < 0 || py >= CANVAS_H as i32 {
                        continue;
                    }
                    for ox in -r..=r {
                        let px = cx + ox;
                        if px < 0 || px >= CANVAS_W as i32 {
                            continue;
                        }
                        if ox * ox + oy * oy > r2 {
                            continue;
                        }
                        if !tone.hit(px, py) {
                            continue;
                        }
                        let idx = (py as usize) * CANVAS_W + (px as usize);
                        layer.pixels[idx] = alpha_over(layer.pixels[idx], cr, cg, cb, a);
                    }
                }
            }
            BrushKind::Eraser => {
                let hr = (size as i32).max(1);
                let box_r = (hr + 2) / 2;
                let outer2 = (hr + 1) * (hr + 1);
                let inner2 = (hr - 1).max(0) * (hr - 1).max(0);
                let span = (outer2 - inner2).max(1) as u32;
                for oy in -box_r..=box_r {
                    let py = cy + oy;
                    if py < 0 || py >= CANVAS_H as i32 {
                        continue;
                    }
                    for ox in -box_r..=box_r {
                        let px = cx + ox;
                        if px < 0 || px >= CANVAS_W as i32 {
                            continue;
                        }
                        let d2 = (ox * 2) * (ox * 2) + (oy * 2) * (oy * 2);
                        let cov = if d2 <= inner2 {
                            255u32
                        } else if d2 < outer2 {
                            ((outer2 - d2) as u32 * 255) / span
                        } else {
                            continue;
                        };
                        let sub_a = ((cov * op + 50) / 100).min(255) as u8;
                        let idx = (py as usize) * CANVAS_W + (px as usize);
                        let (dr, dg, db, da) = RgbaImage::unpack(layer.pixels[idx]);
                        let na = da.saturating_sub(sub_a);
                        layer.pixels[idx] = if na == 0 {
                            TRANSPARENT
                        } else {
                            RgbaImage::pack(dr, dg, db, na)
                        };
                    }
                }
            }
        }
    }

    fn paint_dab_with_symmetry(&mut self, x: i32, y: i32, color: u32, taper_pct: u32) {
        let pts = self.symmetry_points(x, y);
        let brush = self.brush;
        let size = self.brush_size;
        let op = self.brush_opacity;
        let tone = self.tone_pattern;
        let layer = &mut self.layers[self.active_layer];
        for (px, py) in pts {
            Self::stamp_single_dab(layer, px, py, brush, size, op, color, tone, taper_pct);
        }
    }

    fn paint_segment(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
        taper_start: u32,
        taper_end: u32,
    ) {
        let dx = x1 - x0;
        let dy = y1 - y0;
        let dist = dx.abs().max(dy.abs());
        if dist == 0 {
            self.paint_dab_with_symmetry(x1, y1, color, taper_end);
            return;
        }
        let stride = match self.brush {
            BrushKind::Airbrush | BrushKind::Watercolor => (self.brush_size as i32 / 3).max(1),
            _ => 1,
        };
        let mut i = stride;
        while i <= dist {
            let px = x0 + (dx * i) / dist;
            let py = y0 + (dy * i) / dist;
            let taper = if taper_end >= taper_start {
                taper_start + ((taper_end - taper_start) * i as u32) / dist as u32
            } else {
                taper_start - ((taper_start - taper_end) * i as u32) / dist as u32
            };
            self.paint_dab_with_symmetry(px, py, color, taper);
            i += stride;
        }
        if (dist % stride) != 0 {
            self.paint_dab_with_symmetry(x1, y1, color, taper_end);
        }
    }

    /// Begin a pointer stroke with undo snapshot and moving-average stabilizer state.
    pub fn begin_stroke(&mut self, x: i32, y: i32, use_bg: bool) -> bool {
        let cx = x.clamp(0, CANVAS_W as i32 - 1);
        let cy = y.clamp(0, CANVAS_H as i32 - 1);
        self.cursor_px = (cx, cy);
        self.focus = FocusField::None;

        let snap = self.capture_single_layer(self.active_layer);
        self.push_undo_entry(snap);

        let color = if use_bg { self.bg_color } else { self.fg_color };
        self.paint_dab_with_symmetry(cx, cy, color, 85);
        self.active_stroke = Some(ActiveStroke {
            raw_window: vec![(cx, cy)],
            last_pt: (cx, cy),
            step_count: 1,
            use_bg,
        });
        self.mark_dirty();
        true
    }

    /// Update an active pointer drag through the moving-average Stroke Stabilizer (`0..=5`).
    pub fn continue_stroke(&mut self, x: i32, y: i32) -> bool {
        let cx = x.clamp(0, CANVAS_W as i32 - 1);
        let cy = y.clamp(0, CANVAS_H as i32 - 1);
        self.cursor_px = (cx, cy);

        let win_cap = (self.stabilizer as usize) + 1;
        let (prev, next, color, t0, t1) = {
            let Some(st) = self.active_stroke.as_mut() else {
                return false;
            };
            st.raw_window.push((cx, cy));
            if st.raw_window.len() > win_cap {
                let drop_n = st.raw_window.len() - win_cap;
                st.raw_window.drain(0..drop_n);
            }
            let n = st.raw_window.len() as i32;
            let mut sx = 0i32;
            let mut sy = 0i32;
            for &(rx, ry) in &st.raw_window {
                sx += rx;
                sy += ry;
            }
            let avg_x = (sx + n / 2) / n;
            let avg_y = (sy + n / 2) / n;
            if (avg_x, avg_y) == st.last_pt {
                return false;
            }
            let prev = st.last_pt;
            let speed = (avg_x - prev.0).abs().max((avg_y - prev.1).abs());
            // G-Pen expressive velocity taper: fast flicks slim slightly like a nib
            let t0 = if st.step_count <= 2 { 80 } else { 100 };
            let t1 = if speed > 14 { 75 } else { 100 };
            st.last_pt = (avg_x, avg_y);
            st.step_count = st.step_count.saturating_add(1);
            let col = if st.use_bg { self.bg_color } else { self.fg_color };
            (prev, (avg_x, avg_y), col, t0, t1)
        };

        self.paint_segment(prev.0, prev.1, next.0, next.1, color, t0, t1);
        self.mark_dirty();
        true
    }

    /// Finish active stroke, flushing any stabilized lag with a clean exit taper.
    pub fn finish_stroke(&mut self) -> bool {
        let Some(st) = self.active_stroke.take() else {
            return false;
        };
        if let Some(&(fx, fy)) = st.raw_window.last() {
            if (fx, fy) != st.last_pt {
                let col = if st.use_bg { self.bg_color } else { self.fg_color };
                self.paint_segment(st.last_pt.0, st.last_pt.1, fx, fy, col, 90, 40);
                self.mark_dirty();
            }
        }
        true
    }

    /// Draw a complete atomic tapered stroke from `(x0,y0)` to `(x1,y1)` (used by semantic UI & tests).
    pub fn draw_direct_stroke(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let sx0 = x0.clamp(0, CANVAS_W as i32 - 1);
        let sy0 = y0.clamp(0, CANVAS_H as i32 - 1);
        let sx1 = x1.clamp(0, CANVAS_W as i32 - 1);
        let sy1 = y1.clamp(0, CANVAS_H as i32 - 1);

        let snap = self.capture_single_layer(self.active_layer);
        self.push_undo_entry(snap);

        let col = self.fg_color;
        let mx = (sx0 + sx1) / 2;
        let my = (sy0 + sy1) / 2;
        self.paint_dab_with_symmetry(sx0, sy0, col, 45);
        self.paint_segment(sx0, sy0, mx, my, col, 45, 100);
        self.paint_segment(mx, my, sx1, sy1, col, 100, 40);
        self.cursor_px = (sx1, sy1);
        self.mark_dirty();
    }

    // ========================================================================
    // Semantic Direct Canvas Commands (`stroke x0 y0 x1 y1`, `dot x y`, etc.)
    // ========================================================================

    pub fn exec_canvas_command(&mut self, cmd: &str) -> Result<(), String> {
        let parts: Vec<&str> = cmd.split_whitespace().collect();
        if parts.is_empty() {
            return Err(String::from("Empty canvas command"));
        }
        match parts[0].to_ascii_lowercase().as_str() {
            "stroke" | "line" => {
                if parts.len() < 5 {
                    return Err(String::from("Usage: stroke x0 y0 x1 y1"));
                }
                let x0 = parts[1].parse::<i32>().map_err(|_| String::from("Invalid x0"))?;
                let y0 = parts[2].parse::<i32>().map_err(|_| String::from("Invalid y0"))?;
                let x1 = parts[3].parse::<i32>().map_err(|_| String::from("Invalid x1"))?;
                let y1 = parts[4].parse::<i32>().map_err(|_| String::from("Invalid y1"))?;
                self.draw_direct_stroke(x0, y0, x1, y1);
                self.status = format!(
                    "Stroke ({x0},{y0})->({x1},{y1}) with {}",
                    self.brush.name()
                );
                Ok(())
            }
            "dot" | "dab" => {
                if parts.len() < 3 {
                    return Err(String::from("Usage: dot x y"));
                }
                let x = parts[1].parse::<i32>().map_err(|_| String::from("Invalid x"))?;
                let y = parts[2].parse::<i32>().map_err(|_| String::from("Invalid y"))?;
                let snap = self.capture_single_layer(self.active_layer);
                self.push_undo_entry(snap);
                let col = self.fg_color;
                self.paint_dab_with_symmetry(
                    x.clamp(0, CANVAS_W as i32 - 1),
                    y.clamp(0, CANVAS_H as i32 - 1),
                    col,
                    100,
                );
                self.cursor_px = (x.clamp(0, CANVAS_W as i32 - 1), y.clamp(0, CANVAS_H as i32 - 1));
                self.mark_dirty();
                self.status = format!("Dab ({x},{y}) with {}", self.brush.name());
                Ok(())
            }
            "clear" => {
                self.clear_active_layer();
                Ok(())
            }
            "flip" => {
                self.flip_canvas_horizontal();
                Ok(())
            }
            "panel" => {
                let p = parts
                    .get(1)
                    .and_then(|s| PanelPreset::from_id_str(s))
                    .ok_or_else(|| String::from("Usage: panel single|2panel|3panel|4koma"))?;
                self.set_panel_preset(p);
                Ok(())
            }
            "brush" => {
                let b = parts
                    .get(1)
                    .and_then(|s| BrushKind::from_id_str(s))
                    .ok_or_else(|| {
                        String::from("Usage: brush gpen|airbrush|marker|watercolor|screentone|eraser")
                    })?;
                self.set_brush(b);
                Ok(())
            }
            "color" => {
                let raw = parts
                    .get(1)
                    .ok_or_else(|| String::from("Usage: color #RRGGBB"))?
                    .trim_start_matches('#');
                if raw.len() != 6 {
                    return Err(String::from("Color must be 6 hex digits"));
                }
                let rgb = u32::from_str_radix(raw, 16)
                    .map_err(|_| String::from("Invalid hex color"))?;
                self.fg_color = 0xFF00_0000 | rgb;
                self.status = format!("Color set: #{}", raw.to_ascii_uppercase());
                Ok(())
            }
            _ => Err(format!("Unknown canvas command: {}", parts[0])),
        }
    }

    // ========================================================================
    // Filesystem Export & Project Persistence (studio-io)
    // ========================================================================

    pub fn export_png_to_fs_at(
        &mut self,
        fs: &mut dyn FsBackend,
        path: &str,
    ) -> Result<usize, String> {
        let ts = now_ms();
        let img = self.composite_image();
        match export_png_file(&img, fs, path) {
            Ok(bytes) => {
                self.status = format!("Exported PNG {} ({} B)", path, bytes);
                self.sem_log
                    .log_file(ts, LogActor::App, "export.png", path, &format!("{}B", bytes));
                Ok(bytes)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 0, "export.png", path, &e);
                Err(e)
            }
        }
    }

    pub fn export_png_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_png_to_fs_at(fs, DEFAULT_PNG_PATH)
    }

    pub fn export_bmp_to_fs_at(
        &mut self,
        fs: &mut dyn FsBackend,
        path: &str,
    ) -> Result<usize, String> {
        let ts = now_ms();
        let img = self.composite_image();
        match export_bmp_file(&img, fs, path) {
            Ok(bytes) => {
                self.status = format!("Exported BMP {} ({} B)", path, bytes);
                self.sem_log
                    .log_file(ts, LogActor::App, "export.bmp", path, &format!("{}B", bytes));
                Ok(bytes)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 0, "export.bmp", path, &e);
                Err(e)
            }
        }
    }

    pub fn export_bmp_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_bmp_to_fs_at(fs, DEFAULT_BMP_PATH)
    }

    pub fn export_pdf_to_fs_at(
        &mut self,
        fs: &mut dyn FsBackend,
        path: &str,
    ) -> Result<usize, String> {
        let ts = now_ms();
        let img = self.composite_image();
        match export_pdf_file(
            &img,
            &self.title,
            self.panel_preset,
            &self.layers,
            fs,
            path,
        ) {
            Ok(bytes) => {
                self.status = format!("Exported PDF {} ({} B)", path, bytes);
                self.sem_log
                    .log_file(ts, LogActor::App, "export.pdf", path, &format!("{}B", bytes));
                Ok(bytes)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 0, "export.pdf", path, &e);
                Err(e)
            }
        }
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_pdf_to_fs_at(fs, DEFAULT_PDF_PATH)
    }

    pub fn export_svg_to_fs_at(
        &mut self,
        fs: &mut dyn FsBackend,
        path: &str,
    ) -> Result<usize, String> {
        let ts = now_ms();
        let img = self.composite_image();
        match export_svg_file(&img, &self.title, self.panel_preset, fs, path) {
            Ok(bytes) => {
                self.status = format!("Exported SVG {} ({} B)", path, bytes);
                self.sem_log
                    .log_file(ts, LogActor::App, "export.svg", path, &format!("{}B", bytes));
                Ok(bytes)
            }
            Err(e) => {
                self.sem_log.log_error(ts, 0, "export.svg", path, &e);
                Err(e)
            }
        }
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        self.export_svg_to_fs_at(fs, DEFAULT_SVG_PATH)
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<usize, String> {
        let ts = now_ms();
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let snap = InkProjectSnapshot {
            title: self.title.clone(),
            panel_preset: self.panel_preset,
            active_layer: self.active_layer,
            brush: self.brush,
            brush_size: self.brush_size,
            brush_opacity: self.brush_opacity,
            stabilizer: self.stabilizer,
            symmetry: self.symmetry,
            fg_color: self.fg_color,
            bg_color: self.bg_color,
            flipped_h: self.flipped_h,
            layers: self.layers.clone(),
        };
        let json = serialize_ink_json(&snap);
        let bytes = json.as_bytes();
        match fs.write_file(&path, bytes) {
            Ok(()) => {
                self.dirty = false;
                self.status = format!("Saved {} ({} B)", path, bytes.len());
                self.sem_log.log_file(
                    ts,
                    LogActor::App,
                    "project.save",
                    &path,
                    &format!("{}B", bytes.len()),
                );
                Ok(bytes.len())
            }
            Err(e) => {
                self.sem_log.log_error(ts, 0, "project.save", &path, &e);
                Err(e)
            }
        }
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let ts = now_ms();
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.clone()
        };
        let bytes = match fs.read_file(&path, 8 * 1024 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "project.load", &path, &e);
                return Err(e);
            }
        };
        let raw = match core::str::from_utf8(&bytes) {
            Ok(s) => s,
            Err(_) => {
                let err = String::from("Project file is not valid UTF-8");
                self.sem_log.log_error(ts, 0, "project.load", &path, &err);
                return Err(err);
            }
        };
        let snap = match parse_ink_json(raw) {
            Ok(s) => s,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "project.load", &path, &e);
                return Err(e);
            }
        };

        let undo = self.capture_full_doc();
        self.push_undo_entry(undo);

        self.title = snap.title;
        self.panel_preset = snap.panel_preset;
        self.active_layer = snap.active_layer;
        self.brush = snap.brush;
        self.brush_size = snap.brush_size;
        self.brush_opacity = snap.brush_opacity;
        self.stabilizer = snap.stabilizer;
        self.symmetry = snap.symmetry;
        self.fg_color = snap.fg_color;
        self.bg_color = snap.bg_color;
        self.flipped_h = snap.flipped_h;
        self.layers = snap.layers;
        self.dirty = false;
        self.composite_dirty = true;
        self.ensure_composite();
        self.status = format!("Loaded {}", path);
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "project.load",
            &path,
            &format!("{}B", bytes.len()),
        );
        Ok(())
    }

    /// Import PNG/BMP/PPM/JPEG image (from `file_path` if image extension, else `/home/illustration.png`).
    pub fn import_png_from_fs(&mut self, fs: &dyn FsBackend) -> Result<(), String> {
        let ts = now_ms();
        let low = self.file_path.trim().to_ascii_lowercase();
        let path = if low.ends_with(".png")
            || low.ends_with(".bmp")
            || low.ends_with(".ppm")
            || low.ends_with(".jpg")
            || low.ends_with(".jpeg")
        {
            String::from(self.file_path.trim())
        } else {
            String::from(DEFAULT_PNG_PATH)
        };
        let pixels = match import_image_resized(fs, &path) {
            Ok(px) => px,
            Err(e) => {
                self.sem_log.log_error(ts, 0, "import.img", &path, &e);
                return Err(e);
            }
        };
        let undo = self.capture_single_layer(self.active_layer);
        self.push_undo_entry(undo);
        self.layers[self.active_layer].pixels = pixels;
        self.mark_dirty();
        self.status = format!(
            "Imported {} into {}",
            path, self.layers[self.active_layer].name
        );
        self.sem_log.log_file(
            ts,
            LogActor::App,
            "import.img",
            &path,
            &self.layers[self.active_layer].name,
        );
        Ok(())
    }
}
