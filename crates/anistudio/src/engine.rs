//! AniStudio Pro — Animation document state, 12-frame bouncing character + twinkling star
//! showcase, 7 vector/freehand drawing tools, 24-level Undo/Redo, Auto Tween, and I/O.

use alloc::{format, string::String, vec, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use core::f32::consts::PI;
use studio_io::FsBackend;

/// Cross-target monotonic/wall timestamp in milliseconds (pure integer, zero float).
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

use crate::export::{
    export_animated_gif_bytes, export_animated_svg_string, export_spritesheet_png_bytes,
};
use crate::model::{
    hit_test_shape, interpolate_frames, parse_project_json, serialize_project_json,
    smooth_brush_stroke, swatch_color, swatch_name, AnimShape, ColorRgba, Frame, LayerMeta,
    ProjectData, Pt, ShapeKind, LAYER_BG, LAYER_CHAR, LAYER_COUNT, LAYER_FX, MAX_FRAMES, STAGE_H,
    STAGE_W, SWATCH_COUNT,
};

pub const MAX_UNDO: usize = 24;
pub const MAX_TIMELINE_COLS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Select,
    Brush,
    Line,
    Rect,
    Ellipse,
    StarPoly,
    Eraser,
}

impl Tool {
    pub const ALL: [Tool; 7] = [
        Tool::Select,
        Tool::Brush,
        Tool::Line,
        Tool::Rect,
        Tool::Ellipse,
        Tool::StarPoly,
        Tool::Eraser,
    ];

    pub fn from_index(idx: usize) -> Self {
        Self::ALL[idx % Self::ALL.len()]
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Brush => "Brush",
            Tool::Line => "Line",
            Tool::Rect => "Rectangle",
            Tool::Ellipse => "Ellipse",
            Tool::StarPoly => "Star/Polygon",
            Tool::Eraser => "Eraser",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            Tool::Select => "Sel",
            Tool::Brush => "Brsh",
            Tool::Line => "Line",
            Tool::Rect => "Rect",
            Tool::Ellipse => "Oval",
            Tool::StarPoly => "Star",
            Tool::Eraser => "Ersr",
        }
    }

    pub fn shortcut(self) -> &'static str {
        match self {
            Tool::Select => "V",
            Tool::Brush => "B",
            Tool::Line => "L",
            Tool::Rect => "R",
            Tool::Ellipse => "E",
            Tool::StarPoly => "S",
            Tool::Eraser => "X",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

#[derive(Debug, Clone)]
pub enum DragState {
    MoveShape {
        shape_id: u32,
        last_pt: Pt,
        moved: bool,
    },
    BrushStroke {
        pts: Vec<Pt>,
    },
    CreateShape {
        tool: Tool,
        start: Pt,
        current: Pt,
    },
    Erasing {
        erased_any: bool,
    },
}

#[derive(Debug, Clone)]
struct AniSnapshot {
    frames: Vec<Frame>,
    current_frame: usize,
    active_layer: usize,
    selected: Option<u32>,
}

pub struct AniDocument {
    pub width: i32,
    pub height: i32,
    pub bg_color: ColorRgba,
    pub layers: [LayerMeta; LAYER_COUNT],
    pub frames: Vec<Frame>,
    pub current_frame: usize,
    pub active_layer: usize,
    pub timeline_scroll: usize,

    pub fps: u8,
    pub playing: bool,
    pub loop_playback: bool,
    pub onion_skin: bool,

    pub tool: Tool,
    pub swatch_idx: usize,
    pub stroke_width: f32,
    pub fill_enabled: bool,
    pub star_mode: bool,

    pub selected: Option<u32>,
    pub drag: Option<DragState>,
    pub cursor_stage: Pt,
    pub focus: FocusField,
    pub file_path: String,
    pub status: String,
    pub dirty: bool,
    pub sem_log: SemanticLogger,

    next_id: u32,
    next_track_id: u32,
    undo_stack: Vec<AniSnapshot>,
    redo_stack: Vec<AniSnapshot>,
}

impl AniDocument {
    pub fn new() -> Self {
        let mut sem_log = SemanticLogger::new("anistudio");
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
            "anistudio",
            &format!("stage={}x{} frames=12 fps=12", STAGE_W, STAGE_H),
        );
        let mut doc = Self {
            width: STAGE_W,
            height: STAGE_H,
            bg_color: ColorRgba::from_hex(0x0F172A),
            layers: [
                LayerMeta { name: String::from("Background"), visible: true },
                LayerMeta { name: String::from("Character"), visible: true },
                LayerMeta { name: String::from("FX"), visible: true },
            ],
            frames: Vec::new(),
            current_frame: 0,
            active_layer: LAYER_CHAR,
            timeline_scroll: 0,
            fps: 12,
            playing: false,
            loop_playback: true,
            onion_skin: true,
            tool: Tool::Brush,
            swatch_idx: 3, // Sky Cyan
            stroke_width: 3.0,
            fill_enabled: true,
            star_mode: true,
            selected: None,
            drag: None,
            cursor_stage: Pt::new(240.0, 150.0),
            focus: FocusField::None,
            file_path: String::from("/home/animation.ani.json"),
            status: String::from("Ready — 12-frame showcase loaded (Space: Play, O: Onion Skin)"),
            dirty: false,
            sem_log,
            next_id: 1000,
            next_track_id: 500,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.load_showcase_animation();
        doc
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    pub fn alloc_track_id(&mut self) -> u32 {
        let tid = self.next_track_id;
        self.next_track_id = self.next_track_id.wrapping_add(1).max(1);
        tid
    }

    #[inline]
    pub fn active_color(&self) -> ColorRgba {
        swatch_color(self.swatch_idx)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    fn snapshot(&self) -> AniSnapshot {
        AniSnapshot {
            frames: self.frames.clone(),
            current_frame: self.current_frame,
            active_layer: self.active_layer,
            selected: self.selected,
        }
    }

    fn restore_snapshot(&mut self, snap: AniSnapshot) {
        self.frames = snap.frames;
        self.current_frame = snap.current_frame.min(self.frames.len().saturating_sub(1));
        self.active_layer = snap.active_layer.min(LAYER_COUNT - 1);
        self.selected = snap.selected;
        self.drag = None;
        self.ensure_playhead_visible();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        let snap = self.snapshot();
        self.undo_stack.push(snap);
        self.redo_stack.clear();
        self.dirty = true;
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.restore_snapshot(prev);
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        let cur = self.snapshot();
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.restore_snapshot(next);
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    /// Build the preloaded charming 12-frame bouncing character + twinkling star animation showcase.
    pub fn load_showcase_animation(&mut self) {
        self.frames.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.selected = None;
        self.drag = None;
        self.next_id = 1000;
        self.next_track_id = 500;
        self.bg_color = ColorRgba::from_hex(0x0F172A);
        self.layers = [
            LayerMeta { name: String::from("Background"), visible: true },
            LayerMeta { name: String::from("Character"), visible: true },
            LayerMeta { name: String::from("FX"), visible: true },
        ];

        // 12-frame bounce physics parameters: (cy, rx, ry, ear_lag, blink, smile_lift)
        const BOUNCE_KEY: [(f32, f32, f32, f32, bool, f32); 12] = [
            (203.0, 42.0, 23.0,  6.0, true,  3.0), // 0: impact squash
            (178.0, 27.0, 39.0,  8.0, false, 6.0), // 1: launch stretch
            (142.0, 30.0, 36.0,  4.0, false, 7.0), // 2: fast rise
            (114.0, 32.0, 34.0,  1.0, false, 7.0), // 3: mid rise
            ( 95.0, 33.0, 33.0, -2.0, false, 8.0), // 4: near apex
            ( 86.0, 34.0, 32.0, -4.0, false, 9.0), // 5: apex hang-time
            ( 89.0, 34.0, 32.0, -5.0, true,  8.0), // 6: joyful blink at apex
            (102.0, 32.0, 34.0, -6.0, false, 7.0), // 7: start descent
            (126.0, 30.0, 36.0, -7.0, false, 6.0), // 8: mid descent
            (156.0, 28.0, 39.0, -8.0, false, 5.0), // 9: fast fall stretch
            (184.0, 26.0, 41.0, -6.0, false, 4.0), // 10: pre-landing stretch
            (201.0, 40.0, 25.0,  4.0, true,  3.0), // 11: cushion squash
        ];

        for fi in 0..12usize {
            let mut frame = Frame::blank();
            let u = (fi as f32) / 12.0;
            let phase = u * 2.0 * PI;

            // --- Layer 0: Background (layered studio twilight landscape) ---
            let mut push_bg = |tid: u32, kind: ShapeKind, fill: Option<ColorRgba>, stroke: Option<ColorRgba>, sw: f32, op: u8| {
                let id = self.alloc_id();
                frame.layers[LAYER_BG].push(AnimShape {
                    id,
                    track_id: tid,
                    kind,
                    fill,
                    stroke,
                    stroke_width: sw,
                    opacity: op,
                });
            };
            push_bg(1, ShapeKind::Rect { x: 0.0, y: 0.0, w: 480.0, h: 224.0 }, Some(ColorRgba::from_hex(0x111C35)), None, 1.0, 100);
            push_bg(2, ShapeKind::Rect { x: 0.0, y: 170.0, w: 480.0, h: 56.0 }, Some(ColorRgba::from_hex(0x1B2B4E)), None, 1.0, 100);
            // Soft moon glow & crescent disc
            let moon_pulse = 34.0 + libm::sinf(phase) * 3.0;
            push_bg(3, ShapeKind::Ellipse { cx: 392.0, cy: 56.0, rx: moon_pulse, ry: moon_pulse }, Some(ColorRgba::rgba(253, 224, 71, 36)), None, 1.0, 100);
            push_bg(4, ShapeKind::Ellipse { cx: 392.0, cy: 56.0, rx: 22.0, ry: 22.0 }, Some(ColorRgba::from_hex(0xFEF08A)), Some(ColorRgba::from_hex(0xF59E0B)), 1.5, 100);
            // Distant hills
            push_bg(5, ShapeKind::Ellipse { cx: 112.0, cy: 234.0, rx: 168.0, ry: 46.0 }, Some(ColorRgba::from_hex(0x1E3A5F)), None, 1.0, 100);
            push_bg(6, ShapeKind::Ellipse { cx: 374.0, cy: 240.0, rx: 186.0, ry: 52.0 }, Some(ColorRgba::from_hex(0x172D4B)), None, 1.0, 100);
            // Stage floor & horizon rim
            push_bg(7, ShapeKind::Rect { x: 0.0, y: 224.0, w: 480.0, h: 76.0 }, Some(ColorRgba::from_hex(0x1E293B)), None, 1.0, 100);
            push_bg(8, ShapeKind::Line { x1: 0.0, y1: 224.0, x2: 480.0, y2: 224.0 }, None, Some(ColorRgba::from_hex(0x38BDF8)), 2.0, 80);

            // --- Layer 1: Character (charming squash-and-stretch bouncing mascot) ---
            let (cy, rx, ry, ear_lag, blink, smile_lift) = BOUNCE_KEY[fi];
            let cx = 236.0 + libm::sinf(phase) * 28.0;
            let height_above = (203.0 - cy).max(0.0);
            let shadow_rx = (44.0 - height_above * 0.19).clamp(16.0, 44.0);
            let shadow_ry = (8.0 - height_above * 0.03).clamp(3.5, 8.0);

            let mut push_ch = |tid: u32, kind: ShapeKind, fill: Option<ColorRgba>, stroke: Option<ColorRgba>, sw: f32, op: u8| {
                let id = self.alloc_id();
                frame.layers[LAYER_CHAR].push(AnimShape {
                    id,
                    track_id: tid,
                    kind,
                    fill,
                    stroke,
                    stroke_width: sw,
                    opacity: op,
                });
            };

            // Dynamic shadow on ground
            push_ch(
                101,
                ShapeKind::Ellipse { cx, cy: 234.0, rx: shadow_rx, ry: shadow_ry },
                Some(ColorRgba::rgba(7, 11, 22, 175)),
                None,
                1.0,
                100,
            );
            // Cute bunny-like bouncy ears with secondary motion lag
            push_ch(
                102,
                ShapeKind::Ellipse { cx: cx - rx * 0.44, cy: cy - ry * 0.88 + ear_lag * 0.45, rx: 9.0, ry: 17.0 },
                Some(ColorRgba::from_hex(0x6366F1)),
                Some(ColorRgba::from_hex(0xE0E7FF)),
                2.0,
                100,
            );
            push_ch(
                103,
                ShapeKind::Ellipse { cx: cx + rx * 0.44, cy: cy - ry * 0.88 + ear_lag * 0.45, rx: 9.0, ry: 17.0 },
                Some(ColorRgba::from_hex(0x6366F1)),
                Some(ColorRgba::from_hex(0xE0E7FF)),
                2.0,
                100,
            );
            // Main glowing cyan body
            push_ch(
                104,
                ShapeKind::Ellipse { cx, cy, rx, ry },
                Some(ColorRgba::from_hex(0x38BDF8)),
                Some(ColorRgba::from_hex(0x4F46E5)),
                3.0,
                100,
            );
            // Soft tummy highlight
            push_ch(
                105,
                ShapeKind::Ellipse { cx, cy: cy + ry * 0.24, rx: rx * 0.56, ry: ry * 0.44 },
                Some(ColorRgba::from_hex(0xE0F2FE)),
                None,
                1.0,
                85,
            );
            // Eyes (wide or happy blink)
            let eye_y = cy - ry * 0.14;
            let eye_dx = rx * 0.34;
            if blink {
                push_ch(106, ShapeKind::Line { x1: cx - eye_dx - 5.0, y1: eye_y, x2: cx - eye_dx + 5.0, y2: eye_y - 2.0 }, None, Some(ColorRgba::from_hex(0x0F172A)), 3.0, 100);
                push_ch(107, ShapeKind::Line { x1: cx + eye_dx - 5.0, y1: eye_y - 2.0, x2: cx + eye_dx + 5.0, y2: eye_y }, None, Some(ColorRgba::from_hex(0x0F172A)), 3.0, 100);
            } else {
                push_ch(106, ShapeKind::Ellipse { cx: cx - eye_dx, cy: eye_y, rx: 6.0, ry: 7.0 }, Some(ColorRgba::from_hex(0xF8FAFC)), Some(ColorRgba::from_hex(0x0F172A)), 1.5, 100);
                push_ch(107, ShapeKind::Ellipse { cx: cx + eye_dx, cy: eye_y, rx: 6.0, ry: 7.0 }, Some(ColorRgba::from_hex(0xF8FAFC)), Some(ColorRgba::from_hex(0x0F172A)), 1.5, 100);
                let look_x = libm::cosf(phase) * 1.8;
                push_ch(108, ShapeKind::Ellipse { cx: cx - eye_dx + look_x, cy: eye_y - 1.0, rx: 3.0, ry: 3.5 }, Some(ColorRgba::from_hex(0x0F172A)), None, 1.0, 100);
                push_ch(109, ShapeKind::Ellipse { cx: cx + eye_dx + look_x, cy: eye_y - 1.0, rx: 3.0, ry: 3.5 }, Some(ColorRgba::from_hex(0x0F172A)), None, 1.0, 100);
            }
            // Rosy cheeks
            push_ch(110, ShapeKind::Ellipse { cx: cx - rx * 0.56, cy: eye_y + 9.0, rx: 5.5, ry: 3.5 }, Some(ColorRgba::from_hex(0xFB7185)), None, 1.0, 90);
            push_ch(111, ShapeKind::Ellipse { cx: cx + rx * 0.56, cy: eye_y + 9.0, rx: 5.5, ry: 3.5 }, Some(ColorRgba::from_hex(0xFB7185)), None, 1.0, 90);
            // Expressive smile brush stroke
            let my = eye_y + 9.0;
            push_ch(
                112,
                ShapeKind::Brush {
                    pts: vec![
                        Pt::new(cx - 8.0, my),
                        Pt::new(cx - 3.0, my + smile_lift * 0.65),
                        Pt::new(cx + 3.0, my + smile_lift * 0.65),
                        Pt::new(cx + 8.0, my),
                    ],
                },
                None,
                Some(ColorRgba::from_hex(0x0F172A)),
                2.5,
                100,
            );

            // --- Layer 2: FX (twinkling golden & mint stars + bounce energy arcs) ---
            let mut push_fx = |tid: u32, kind: ShapeKind, fill: Option<ColorRgba>, stroke: Option<ColorRgba>, sw: f32, op: u8| {
                let id = self.alloc_id();
                frame.layers[LAYER_FX].push(AnimShape {
                    id,
                    track_id: tid,
                    kind,
                    fill,
                    stroke,
                    stroke_width: sw,
                    opacity: op,
                });
            };

            let stars: [(u32, f32, f32, f32, ColorRgba, ColorRgba); 4] = [
                (201,  72.0,  58.0, 0.0,  ColorRgba::from_hex(0xF59E0B), ColorRgba::from_hex(0xFEF08A)),
                (202, 152.0,  40.0, 1.6,  ColorRgba::from_hex(0xFDE047), ColorRgba::from_hex(0xF8FAFC)),
                (203, 306.0,  46.0, 3.1,  ColorRgba::from_hex(0x10B981), ColorRgba::from_hex(0xA7F3D0)),
                (204, 434.0, 122.0, 4.7,  ColorRgba::from_hex(0xF43F5E), ColorRgba::from_hex(0xFDA4AF)),
            ];
            for &(tid, sx, sy, offset, col_a, col_b) in &stars {
                let twinkle = 0.5 + 0.5 * libm::sinf(phase + offset);
                let outer_r = 7.0 + twinkle * 8.5;
                let inner_r = outer_r * 0.42;
                let rot = (fi as f32) * 15.0 + offset * 20.0;
                let col = col_a.lerp(col_b, twinkle);
                push_fx(
                    tid,
                    ShapeKind::StarPoly {
                        cx: sx,
                        cy: sy + libm::cosf(phase + offset) * 3.0,
                        outer_r,
                        inner_r,
                        points: 5,
                        rotation_deg: rot,
                    },
                    Some(col),
                    Some(ColorRgba::from_hex(0xFFFFFF)),
                    1.0,
                    (65.0 + twinkle * 35.0) as u8,
                );
            }

            // Orbiting mini sparkle following character
            let spark_ang = phase * 1.0 + 0.8;
            push_fx(
                205,
                ShapeKind::StarPoly {
                    cx: cx + libm::cosf(spark_ang) * 58.0,
                    cy: cy - 12.0 + libm::sinf(spark_ang) * 26.0,
                    outer_r: 6.0 + 3.5 * (0.5 + 0.5 * libm::cosf(phase * 2.0)),
                    inner_r: 2.5,
                    points: 4,
                    rotation_deg: (fi as f32) * 30.0,
                },
                Some(ColorRgba::from_hex(0xA855F7)),
                Some(ColorRgba::from_hex(0xF5D0FE)),
                1.0,
                95,
            );

            // Bounce impact dust puffs & motion lines on landing frames (0, 1, 11)
            if fi == 0 || fi == 1 || fi == 11 {
                let spread = if fi == 1 { 56.0 } else { 44.0 };
                let puff_r = if fi == 1 { 6.0 } else { 8.5 };
                push_fx(
                    210,
                    ShapeKind::Ellipse { cx: cx - spread, cy: 224.0, rx: puff_r, ry: puff_r * 0.65 },
                    Some(ColorRgba::rgba(186, 230, 253, 180)),
                    None,
                    1.0,
                    90,
                );
                push_fx(
                    211,
                    ShapeKind::Ellipse { cx: cx + spread, cy: 224.0, rx: puff_r, ry: puff_r * 0.65 },
                    Some(ColorRgba::rgba(186, 230, 253, 180)),
                    None,
                    1.0,
                    90,
                );
                push_fx(
                    212,
                    ShapeKind::Line { x1: cx - spread - 12.0, y1: 214.0, x2: cx - spread - 4.0, y2: 220.0 },
                    None,
                    Some(ColorRgba::from_hex(0x38BDF8)),
                    2.0,
                    85,
                );
                push_fx(
                    213,
                    ShapeKind::Line { x1: cx + spread + 12.0, y1: 214.0, x2: cx + spread + 4.0, y2: 220.0 },
                    None,
                    Some(ColorRgba::from_hex(0x38BDF8)),
                    2.0,
                    85,
                );
            }

            self.frames.push(frame);
        }

        self.current_frame = 0;
        self.timeline_scroll = 0;
        self.dirty = false;
        self.status = String::from("12-frame showcase ready — Space: Play, O: Onion Skin, F6: Dup Frame");
    }

    /// Start a clean 1-frame blank animation project.
    pub fn new_blank_project(&mut self) {
        self.push_undo();
        self.frames = vec![Frame::blank()];
        self.current_frame = 0;
        self.timeline_scroll = 0;
        self.active_layer = LAYER_CHAR;
        self.selected = None;
        self.playing = false;
        self.status = String::from("Created new blank animation (1 frame)");
    }

    pub fn selected_shape(&self) -> Option<&AnimShape> {
        let sid = self.selected?;
        let frame = self.frames.get(self.current_frame)?;
        for li in 0..LAYER_COUNT {
            if let Some(sh) = frame.layers[li].iter().find(|s| s.id == sid) {
                return Some(sh);
            }
        }
        None
    }

    pub fn total_shapes_in_current_frame(&self) -> usize {
        self.frames
            .get(self.current_frame)
            .map(|f| f.total_shapes())
            .unwrap_or(0)
    }

    pub fn ensure_playhead_visible(&mut self) {
        if self.current_frame < self.timeline_scroll {
            self.timeline_scroll = self.current_frame;
        } else if self.current_frame >= self.timeline_scroll + MAX_TIMELINE_COLS {
            self.timeline_scroll = self.current_frame + 1 - MAX_TIMELINE_COLS;
        }
        let max_scroll = self.frames.len().saturating_sub(MAX_TIMELINE_COLS);
        if self.timeline_scroll > max_scroll {
            self.timeline_scroll = max_scroll;
        }
    }

    // ========================================================================
    // Playback & Timeline Controls
    // ========================================================================

    pub fn toggle_play(&mut self) {
        self.playing = !self.playing;
        self.drag = None;
        self.status = if self.playing {
            format!("Playing ({} FPS, {} frames)", self.fps, self.frames.len())
        } else {
            format!("Paused at Frame {}/{}", self.current_frame + 1, self.frames.len())
        };
    }

    pub fn toggle_loop(&mut self) {
        self.loop_playback = !self.loop_playback;
        self.status = String::from(if self.loop_playback { "Loop Playback ON" } else { "Loop Playback OFF" });
    }

    pub fn toggle_onion_skin(&mut self) {
        self.onion_skin = !self.onion_skin;
        self.status = String::from(if self.onion_skin {
            "Onion Skin ON (Prev: Rose, Next: Cyan)"
        } else {
            "Onion Skin OFF"
        });
    }

    pub fn set_fps(&mut self, fps: u8) {
        self.fps = match fps {
            0..=8 => 6,
            9..=18 => 12,
            _ => 24,
        };
        self.status = format!("Playback speed: {} FPS", self.fps);
    }

    /// Advance one animation frame during live playback; returns true if frame changed.
    pub fn step_playback(&mut self) -> bool {
        if !self.playing || self.frames.is_empty() {
            return false;
        }
        if self.current_frame + 1 < self.frames.len() {
            self.current_frame += 1;
            self.ensure_playhead_visible();
            true
        } else if self.loop_playback {
            self.current_frame = 0;
            self.ensure_playhead_visible();
            true
        } else {
            self.playing = false;
            self.status = String::from("Playback finished");
            true
        }
    }

    pub fn select_frame(&mut self, idx: usize) {
        if idx < self.frames.len() {
            self.playing = false;
            self.current_frame = idx;
            self.selected = None;
            self.drag = None;
            self.ensure_playhead_visible();
            self.status = format!("Frame {} / {}", self.current_frame + 1, self.frames.len());
        }
    }

    pub fn first_frame(&mut self) {
        self.select_frame(0);
    }

    pub fn last_frame(&mut self) {
        let last = self.frames.len().saturating_sub(1);
        self.select_frame(last);
    }

    pub fn prev_frame(&mut self) {
        self.playing = false;
        if self.current_frame > 0 {
            self.current_frame -= 1;
        } else if self.loop_playback && !self.frames.is_empty() {
            self.current_frame = self.frames.len() - 1;
        }
        self.selected = None;
        self.ensure_playhead_visible();
        self.status = format!("Frame {} / {}", self.current_frame + 1, self.frames.len());
    }

    pub fn next_frame(&mut self) {
        self.playing = false;
        if self.current_frame + 1 < self.frames.len() {
            self.current_frame += 1;
        } else if self.loop_playback {
            self.current_frame = 0;
        }
        self.selected = None;
        self.ensure_playhead_visible();
        self.status = format!("Frame {} / {}", self.current_frame + 1, self.frames.len());
    }

    pub fn scroll_timeline(&mut self, delta: i32) {
        let max_scroll = self.frames.len().saturating_sub(MAX_TIMELINE_COLS);
        let next = (self.timeline_scroll as i32 + delta).clamp(0, max_scroll as i32) as usize;
        self.timeline_scroll = next;
    }

    pub fn select_layer(&mut self, layer: usize) {
        if layer < LAYER_COUNT {
            self.active_layer = layer;
            self.selected = None;
            self.status = format!("Active Layer: {}", self.layers[layer].name);
        }
    }

    pub fn toggle_layer_visible(&mut self, layer: usize) {
        if layer < LAYER_COUNT {
            self.layers[layer].visible = !self.layers[layer].visible;
            self.status = format!(
                "Layer {}: {}",
                self.layers[layer].name,
                if self.layers[layer].visible { "Visible" } else { "Hidden" }
            );
        }
    }

    /// Insert a blank frame right after the current frame.
    pub fn insert_blank_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Maximum {} frames reached", MAX_FRAMES);
            return false;
        }
        self.playing = false;
        self.push_undo();
        let insert_at = self.current_frame + 1;
        self.frames.insert(insert_at, Frame::blank());
        self.current_frame = insert_at;
        self.selected = None;
        self.ensure_playhead_visible();
        self.status = format!("Inserted blank Frame {} / {}", self.current_frame + 1, self.frames.len());
        true
    }

    /// Duplicate the current frame (`F6`) preserving `track_id`s so Auto Tween matches shapes!
    pub fn duplicate_frame(&mut self) -> bool {
        if self.frames.len() >= MAX_FRAMES {
            self.status = format!("Maximum {} frames reached", MAX_FRAMES);
            return false;
        }
        self.playing = false;
        self.push_undo();
        let mut cloned = self.frames[self.current_frame].clone();
        for li in 0..LAYER_COUNT {
            for sh in &mut cloned.layers[li] {
                sh.id = self.alloc_id();
            }
        }
        let insert_at = self.current_frame + 1;
        self.frames.insert(insert_at, cloned);
        self.current_frame = insert_at;
        self.selected = None;
        self.ensure_playhead_visible();
        self.status = format!("Duplicated to Frame {} / {}", self.current_frame + 1, self.frames.len());
        true
    }

    /// Delete the current frame (or clear it if it is the only remaining frame).
    pub fn delete_frame(&mut self) -> bool {
        self.playing = false;
        self.push_undo();
        if self.frames.len() <= 1 {
            self.frames[0] = Frame::blank();
            self.selected = None;
            self.status = String::from("Cleared Frame 1 (minimum 1 frame)");
            return true;
        }
        self.frames.remove(self.current_frame);
        if self.current_frame >= self.frames.len() {
            self.current_frame = self.frames.len() - 1;
        }
        self.selected = None;
        self.ensure_playhead_visible();
        self.status = format!("Deleted frame ({} remaining)", self.frames.len());
        true
    }

    /// Clear all shapes in the active layer on the current frame.
    pub fn clear_active_cell(&mut self) -> bool {
        if self.frames[self.current_frame].layers[self.active_layer].is_empty() {
            return false;
        }
        self.push_undo();
        self.frames[self.current_frame].layers[self.active_layer].clear();
        self.selected = None;
        self.status = format!(
            "Cleared {} on Frame {}",
            self.layers[self.active_layer].name,
            self.current_frame + 1
        );
        true
    }

    /// **Auto Tween**: smoothly interpolates matching vector shapes' position, size, and color
    /// between two keyframes.
    /// - If blank frames sit between two non-empty keyframes around the playhead, fills all of them.
    /// - Otherwise inserts 3 smooth in-between frames between the current keyframe and its neighbor.
    /// Returns the number of tweened frames produced.
    pub fn auto_tween(&mut self) -> usize {
        if self.frames.len() < 2 {
            self.status = String::from("Auto Tween needs at least 2 keyframes");
            return 0;
        }
        self.playing = false;

        // Mode 1: Detect blank gap around current_frame between two non-empty keyframes
        let cur = self.current_frame;
        let is_blank = |f: &Frame| f.is_empty();
        let gap_pair = if is_blank(&self.frames[cur]) {
            let prev_kf = (0..cur).rev().find(|&i| !is_blank(&self.frames[i]));
            let next_kf = (cur + 1..self.frames.len()).find(|&i| !is_blank(&self.frames[i]));
            prev_kf.zip(next_kf)
        } else if cur + 1 < self.frames.len() && is_blank(&self.frames[cur + 1]) {
            let next_kf = (cur + 2..self.frames.len()).find(|&i| !is_blank(&self.frames[i]));
            next_kf.map(|b| (cur, b))
        } else {
            None
        };

        if let Some((kf_a, kf_b)) = gap_pair {
            let steps = kf_b - kf_a;
            if steps >= 2 {
                self.push_undo();
                let fa = self.frames[kf_a].clone();
                let fb = self.frames[kf_b].clone();
                let mut nid = self.next_id;
                let mut count = 0usize;
                for k in (kf_a + 1)..kf_b {
                    let t = (k - kf_a) as f32 / (steps as f32);
                    self.frames[k] = interpolate_frames(&fa, &fb, t, &mut nid);
                    count += 1;
                }
                self.next_id = nid;
                self.current_frame = kf_a + 1;
                self.ensure_playhead_visible();
                self.status = format!(
                    "Auto Tween filled {} frames between F{} and F{}",
                    count,
                    kf_a + 1,
                    kf_b + 1
                );
                return count;
            }
        }

        // Mode 2: Insert up to 3 smooth in-between frames between adjacent keyframes
        let avail = MAX_FRAMES.saturating_sub(self.frames.len());
        if avail == 0 {
            self.status = format!("Auto Tween: max {} frames reached", MAX_FRAMES);
            return 0;
        }
        let inbetweens = avail.min(3);
        let (kf_a, kf_b) = if cur + 1 < self.frames.len() {
            (cur, cur + 1)
        } else {
            (cur - 1, cur)
        };
        let fa = self.frames[kf_a].clone();
        let fb = self.frames[kf_b].clone();
        self.push_undo();
        let mut nid = self.next_id;
        for step in 1..=inbetweens {
            let t = (step as f32) / ((inbetweens + 1) as f32);
            let tween_frame = interpolate_frames(&fa, &fb, t, &mut nid);
            self.frames.insert(kf_a + step, tween_frame);
        }
        self.next_id = nid;
        self.current_frame = kf_a + 1;
        self.selected = None;
        self.ensure_playhead_visible();
        self.status = format!(
            "Auto Tween inserted {} smooth frames (F{} -> F{})",
            inbetweens,
            kf_a + 1,
            kf_a + inbetweens + 2
        );
        inbetweens
    }

    // ========================================================================
    // Style & Shape Editing Controls
    // ========================================================================

    pub fn set_swatch(&mut self, idx: usize) {
        self.swatch_idx = idx % SWATCH_COUNT;
        let col = self.active_color();
        let fill_enabled = self.fill_enabled;
        if let Some(sid) = self.selected {
            self.push_undo();
            if let Some(sh) = self.find_shape_mut(sid) {
                match sh.kind {
                    ShapeKind::Brush { .. } | ShapeKind::Line { .. } => {
                        sh.stroke = Some(col);
                    }
                    _ => {
                        if sh.fill.is_some() || fill_enabled {
                            sh.fill = Some(col);
                        } else {
                            sh.stroke = Some(col);
                        }
                    }
                }
            }
        }
        self.status = format!("Color: {}", swatch_name(self.swatch_idx));
    }

    pub fn adjust_stroke_width(&mut self, delta: f32) {
        self.stroke_width = (self.stroke_width + delta).clamp(1.0, 12.0);
        if let Some(sid) = self.selected {
            self.push_undo();
            let sw = self.stroke_width;
            if let Some(sh) = self.find_shape_mut(sid) {
                sh.stroke_width = sw;
            }
        }
        self.status = format!("Stroke Width: {}px", self.stroke_width as i32);
    }

    pub fn toggle_fill(&mut self) {
        self.fill_enabled = !self.fill_enabled;
        let fill_on = self.fill_enabled;
        let col = self.active_color();
        if let Some(sid) = self.selected {
            self.push_undo();
            if let Some(sh) = self.find_shape_mut(sid) {
                if !matches!(sh.kind, ShapeKind::Brush { .. } | ShapeKind::Line { .. }) {
                    sh.fill = if fill_on { Some(col) } else { None };
                    if sh.fill.is_none() && sh.stroke.is_none() {
                        sh.stroke = Some(col);
                    }
                }
            }
        }
        self.status = String::from(if self.fill_enabled { "Fill: ON" } else { "Fill: OFF (Outline)" });
    }

    pub fn toggle_star_mode(&mut self) {
        self.star_mode = !self.star_mode;
        self.status = String::from(if self.star_mode {
            "Shape Mode: 5-Point Star"
        } else {
            "Shape Mode: Regular Hexagon"
        });
    }

    fn find_shape_mut(&mut self, sid: u32) -> Option<&mut AnimShape> {
        let frame = self.frames.get_mut(self.current_frame)?;
        for layer in &mut frame.layers {
            if let Some(sh) = layer.iter_mut().find(|s| s.id == sid) {
                return Some(sh);
            }
        }
        None
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(sid) = self.selected else { return false; };
        self.push_undo();
        let frame = &mut self.frames[self.current_frame];
        for li in 0..LAYER_COUNT {
            if let Some(pos) = frame.layers[li].iter().position(|s| s.id == sid) {
                frame.layers[li].remove(pos);
                self.selected = None;
                self.status = format!("Deleted shape #{sid}");
                return true;
            }
        }
        false
    }

    pub fn duplicate_selected(&mut self) -> bool {
        let Some(sid) = self.selected else { return false; };
        let found = {
            let frame = &self.frames[self.current_frame];
            let mut res = None;
            for li in 0..LAYER_COUNT {
                if let Some(sh) = frame.layers[li].iter().find(|s| s.id == sid) {
                    res = Some((li, sh.clone()));
                    break;
                }
            }
            res
        };
        let Some((li, mut sh)) = found else { return false; };
        self.push_undo();
        sh.id = self.alloc_id();
        sh.track_id = self.alloc_track_id();
        sh.translate(16.0, 12.0);
        let new_id = sh.id;
        self.frames[self.current_frame].layers[li].push(sh);
        self.selected = Some(new_id);
        self.status = format!("Duplicated shape -> #{new_id}");
        true
    }

    pub fn bring_to_front(&mut self) -> bool {
        let Some(sid) = self.selected else { return false; };
        let frame = &mut self.frames[self.current_frame];
        for li in 0..LAYER_COUNT {
            if let Some(pos) = frame.layers[li].iter().position(|s| s.id == sid) {
                if pos + 1 == frame.layers[li].len() {
                    return false;
                }
                self.push_undo();
                let item = self.frames[self.current_frame].layers[li].remove(pos);
                self.frames[self.current_frame].layers[li].push(item);
                self.status = String::from("Brought shape to front");
                return true;
            }
        }
        false
    }

    pub fn send_to_back(&mut self) -> bool {
        let Some(sid) = self.selected else { return false; };
        let frame = &mut self.frames[self.current_frame];
        for li in 0..LAYER_COUNT {
            if let Some(pos) = frame.layers[li].iter().position(|s| s.id == sid) {
                if pos == 0 {
                    return false;
                }
                self.push_undo();
                let item = self.frames[self.current_frame].layers[li].remove(pos);
                self.frames[self.current_frame].layers[li].insert(0, item);
                self.status = String::from("Sent shape to back");
                return true;
            }
        }
        false
    }

    pub fn nudge_selected(&mut self, dx: f32, dy: f32) -> bool {
        let Some(sid) = self.selected else { return false; };
        self.push_undo();
        if let Some(sh) = self.find_shape_mut(sid) {
            sh.translate(dx, dy);
            return true;
        }
        false
    }

    pub fn add_shape_kind(&mut self, kind: ShapeKind) -> u32 {
        self.playing = false;
        self.push_undo();
        let id = self.alloc_id();
        let tid = self.alloc_track_id();
        let col = self.active_color();
        let is_stroke_only = matches!(kind, ShapeKind::Brush { .. } | ShapeKind::Line { .. });
        let fill = if !is_stroke_only && self.fill_enabled {
            Some(col)
        } else {
            None
        };
        let stroke = if is_stroke_only {
            Some(col)
        } else {
            Some(if self.fill_enabled {
                ColorRgba::from_hex(0xF8FAFC)
            } else {
                col
            })
        };
        let kind_name = kind.type_name();
        let sh = AnimShape {
            id,
            track_id: tid,
            kind,
            fill,
            stroke,
            stroke_width: self.stroke_width,
            opacity: 100,
        };
        self.frames[self.current_frame].layers[self.active_layer].push(sh);
        self.selected = Some(id);
        self.status = format!("Drew {kind_name} #{id} on Frame {}", self.current_frame + 1);
        id
    }

    /// Add a quick vector shape of the current tool onto the active layer/frame (great for UI & AI agents).
    pub fn add_quick_shape(&mut self) -> u32 {
        self.playing = false;
        self.push_undo();
        let id = self.alloc_id();
        let tid = self.alloc_track_id();
        let col = self.active_color();
        let offset = ((id % 5) as f32) * 14.0;
        let cx = 180.0 + offset;
        let cy = 120.0 + offset * 0.6;
        let fill = if self.fill_enabled { Some(col) } else { None };
        let stroke = Some(if self.fill_enabled {
            ColorRgba::from_hex(0xF8FAFC)
        } else {
            col
        });
        let kind = match self.tool {
            Tool::Brush => ShapeKind::Brush {
                pts: smooth_brush_stroke(&[
                    Pt::new(cx - 35.0, cy + 8.0),
                    Pt::new(cx - 12.0, cy - 18.0),
                    Pt::new(cx + 14.0, cy + 16.0),
                    Pt::new(cx + 38.0, cy - 10.0),
                ]),
            },
            Tool::Line => ShapeKind::Line {
                x1: cx - 40.0,
                y1: cy + 12.0,
                x2: cx + 40.0,
                y2: cy - 12.0,
            },
            Tool::Rect => ShapeKind::Rect {
                x: cx - 32.0,
                y: cy - 22.0,
                w: 64.0,
                h: 44.0,
            },
            Tool::StarPoly => ShapeKind::StarPoly {
                cx,
                cy,
                outer_r: 24.0,
                inner_r: if self.star_mode { 10.5 } else { 24.0 },
                points: if self.star_mode { 5 } else { 6 },
                rotation_deg: 0.0,
            },
            Tool::Ellipse | Tool::Select | Tool::Eraser => ShapeKind::Ellipse {
                cx,
                cy,
                rx: 28.0,
                ry: 24.0,
            },
        };
        let is_stroke_only = matches!(kind, ShapeKind::Brush { .. } | ShapeKind::Line { .. });
        let sh = AnimShape {
            id,
            track_id: tid,
            kind,
            fill: if is_stroke_only { None } else { fill },
            stroke: if is_stroke_only { Some(col) } else { stroke },
            stroke_width: self.stroke_width,
            opacity: 100,
        };
        let kind_name = sh.kind.type_name();
        self.frames[self.current_frame].layers[self.active_layer].push(sh);
        self.selected = Some(id);
        self.status = format!("Added {kind_name} on Frame {}", self.current_frame + 1);
        id
    }

    // ========================================================================
    // Interactive Stage Pointer Painting & Selection
    // ========================================================================

    pub fn begin_stage_press(&mut self, pt: Pt) {
        self.focus = FocusField::None;
        self.playing = false;
        self.cursor_stage = pt;

        match self.tool {
            Tool::Select => {
                // Hit-test topmost shape on active layer first, then other visible layers
                let hit = self.hit_test_at(pt);
                self.selected = hit;
                if let Some(sid) = hit {
                    self.drag = Some(DragState::MoveShape {
                        shape_id: sid,
                        last_pt: pt,
                        moved: false,
                    });
                    self.status = format!("Selected shape #{sid}");
                } else {
                    self.drag = None;
                    self.status = String::from("Selection cleared");
                }
            }
            Tool::Brush => {
                self.selected = None;
                self.drag = Some(DragState::BrushStroke { pts: vec![pt] });
            }
            Tool::Line | Tool::Rect | Tool::Ellipse | Tool::StarPoly => {
                self.selected = None;
                self.drag = Some(DragState::CreateShape {
                    tool: self.tool,
                    start: pt,
                    current: pt,
                });
            }
            Tool::Eraser => {
                self.selected = None;
                let erased = self.erase_at(pt, false);
                self.drag = Some(DragState::Erasing { erased_any: erased });
            }
        }
    }

    pub fn update_stage_drag(&mut self, pt: Pt) -> bool {
        self.cursor_stage = pt;
        let Some(mut drag) = self.drag.take() else {
            return false;
        };
        let mut changed = false;
        match &mut drag {
            DragState::MoveShape { shape_id, last_pt, moved } => {
                let dx = pt.x - last_pt.x;
                let dy = pt.y - last_pt.y;
                if dx * dx + dy * dy > 0.25 {
                    if !*moved {
                        self.push_undo();
                        *moved = true;
                    }
                    let sid = *shape_id;
                    if let Some(sh) = self.find_shape_mut(sid) {
                        sh.translate(dx, dy);
                    }
                    *last_pt = pt;
                    changed = true;
                }
            }
            DragState::BrushStroke { pts } => {
                if pts.last().map(|p| p.dist_sq(pt) >= 4.0).unwrap_or(true) && pts.len() < 256 {
                    pts.push(pt);
                    changed = true;
                }
            }
            DragState::CreateShape { current, .. } => {
                *current = pt;
                changed = true;
            }
            DragState::Erasing { erased_any } => {
                if self.erase_at(pt, *erased_any) {
                    *erased_any = true;
                    changed = true;
                }
            }
        }
        self.drag = Some(drag);
        changed
    }

    pub fn finish_stage_drag(&mut self) -> bool {
        let Some(drag) = self.drag.take() else {
            return false;
        };
        match drag {
            DragState::MoveShape { moved, .. } => moved,
            DragState::Erasing { erased_any } => erased_any,
            DragState::BrushStroke { pts } => {
                if pts.is_empty() {
                    return false;
                }
                self.push_undo();
                let smooth = smooth_brush_stroke(&pts);
                let id = self.alloc_id();
                let tid = self.alloc_track_id();
                let sh = AnimShape {
                    id,
                    track_id: tid,
                    kind: ShapeKind::Brush { pts: smooth },
                    fill: None,
                    stroke: Some(self.active_color()),
                    stroke_width: self.stroke_width,
                    opacity: 100,
                };
                self.frames[self.current_frame].layers[self.active_layer].push(sh);
                self.selected = Some(id);
                self.status = format!("Brush stroke drawn on Frame {}", self.current_frame + 1);
                true
            }
            DragState::CreateShape { tool, start, current } => {
                let Some(sh) = self.build_shape_from_drag(tool, start, current) else {
                    return false;
                };
                self.push_undo();
                let id = sh.id;
                let nm = sh.kind.type_name();
                self.frames[self.current_frame].layers[self.active_layer].push(sh);
                self.selected = Some(id);
                self.status = format!("Drew {nm} on Frame {}", self.current_frame + 1);
                true
            }
        }
    }

    pub fn preview_shape(&self) -> Option<AnimShape> {
        match self.drag.as_ref()? {
            DragState::BrushStroke { pts } => Some(AnimShape {
                id: 0,
                track_id: 0,
                kind: ShapeKind::Brush { pts: pts.clone() },
                fill: None,
                stroke: Some(self.active_color()),
                stroke_width: self.stroke_width,
                opacity: 100,
            }),
            DragState::CreateShape { tool, start, current } => {
                self.build_shape_preview(*tool, *start, *current, 0, 0)
            }
            _ => None,
        }
    }

    fn build_shape_from_drag(&mut self, tool: Tool, start: Pt, end: Pt) -> Option<AnimShape> {
        let id = self.alloc_id();
        let tid = self.alloc_track_id();
        self.build_shape_preview(tool, start, end, id, tid)
    }

    fn build_shape_preview(
        &self,
        tool: Tool,
        start: Pt,
        end: Pt,
        id: u32,
        track_id: u32,
    ) -> Option<AnimShape> {
        let col = self.active_color();
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let dist = libm::sqrtf(dx * dx + dy * dy);
        if dist < 2.0 {
            return None;
        }
        let fill = if self.fill_enabled { Some(col) } else { None };
        let stroke = Some(if self.fill_enabled {
            ColorRgba::from_hex(0xF8FAFC)
        } else {
            col
        });
        match tool {
            Tool::Line => Some(AnimShape {
                id,
                track_id,
                kind: ShapeKind::Line {
                    x1: start.x,
                    y1: start.y,
                    x2: end.x,
                    y2: end.y,
                },
                fill: None,
                stroke: Some(col),
                stroke_width: self.stroke_width,
                opacity: 100,
            }),
            Tool::Rect => Some(AnimShape {
                id,
                track_id,
                kind: ShapeKind::Rect {
                    x: start.x.min(end.x),
                    y: start.y.min(end.y),
                    w: libm::fabsf(dx).max(2.0),
                    h: libm::fabsf(dy).max(2.0),
                },
                fill,
                stroke,
                stroke_width: self.stroke_width,
                opacity: 100,
            }),
            Tool::Ellipse => Some(AnimShape {
                id,
                track_id,
                kind: ShapeKind::Ellipse {
                    cx: (start.x + end.x) * 0.5,
                    cy: (start.y + end.y) * 0.5,
                    rx: (libm::fabsf(dx) * 0.5).max(2.0),
                    ry: (libm::fabsf(dy) * 0.5).max(2.0),
                },
                fill,
                stroke,
                stroke_width: self.stroke_width,
                opacity: 100,
            }),
            Tool::StarPoly => {
                let outer_r = dist.max(4.0);
                let inner_r = if self.star_mode { outer_r * 0.44 } else { outer_r };
                let points = if self.star_mode { 5 } else { 6 };
                Some(AnimShape {
                    id,
                    track_id,
                    kind: ShapeKind::StarPoly {
                        cx: start.x,
                        cy: start.y,
                        outer_r,
                        inner_r,
                        points,
                        rotation_deg: 0.0,
                    },
                    fill,
                    stroke,
                    stroke_width: self.stroke_width,
                    opacity: 100,
                })
            }
            _ => None,
        }
    }

    fn hit_test_at(&self, pt: Pt) -> Option<u32> {
        let frame = self.frames.get(self.current_frame)?;
        // Prioritize active layer if visible
        if self.layers[self.active_layer].visible {
            for sh in frame.layers[self.active_layer].iter().rev() {
                if hit_test_shape(sh, pt, 6.0) {
                    return Some(sh.id);
                }
            }
        }
        // Fallback: check other visible layers top-to-bottom (FX -> Char -> BG)
        for li in (0..LAYER_COUNT).rev() {
            if li == self.active_layer || !self.layers[li].visible {
                continue;
            }
            for sh in frame.layers[li].iter().rev() {
                if hit_test_shape(sh, pt, 6.0) {
                    return Some(sh.id);
                }
            }
        }
        None
    }

    fn erase_at(&mut self, pt: Pt, already_pushed_undo: bool) -> bool {
        let tol = (self.stroke_width * 1.5).max(8.0);
        let pos = self.frames[self.current_frame].layers[self.active_layer]
            .iter()
            .rposition(|sh| hit_test_shape(sh, pt, tol));
        if let Some(idx) = pos {
            if !already_pushed_undo {
                self.push_undo();
            }
            let removed = self.frames[self.current_frame].layers[self.active_layer].remove(idx);
            if self.selected == Some(removed.id) {
                self.selected = None;
            }
            self.status = format!("Erased {} on {}", removed.kind.type_name(), self.layers[self.active_layer].name);
            true
        } else {
            false
        }
    }

    // ========================================================================
    // Project Persistence & Industry Format Export
    // ========================================================================

    pub fn base_path_stem(&self) -> String {
        let p = self.file_path.trim();
        let clean = if p.is_empty() { "/home/animation.ani.json" } else { p };
        let stem = clean
            .strip_suffix(".ani.json")
            .or_else(|| clean.strip_suffix(".json"))
            .or_else(|| clean.strip_suffix(".gif"))
            .or_else(|| clean.strip_suffix(".svg"))
            .or_else(|| clean.strip_suffix(".png"))
            .unwrap_or(clean);
        String::from(stem)
    }

    pub fn normalized_project_path(&self) -> String {
        format!("{}.ani.json", self.base_path_stem())
    }

    pub fn gif_export_path(&self) -> String {
        format!("{}.gif", self.base_path_stem())
    }

    pub fn svg_export_path(&self) -> String {
        format!("{}.svg", self.base_path_stem())
    }

    pub fn spritesheet_export_path(&self) -> String {
        format!("{}_sheet.png", self.base_path_stem())
    }

    pub fn to_project_data(&self) -> ProjectData {
        ProjectData {
            width: self.width,
            height: self.height,
            fps: self.fps,
            loop_playback: self.loop_playback,
            onion_skin: self.onion_skin,
            bg_color: self.bg_color,
            layers: self.layers.clone(),
            frames: self.frames.clone(),
        }
    }

    pub fn serialize_project_json(&self) -> String {
        serialize_project_json(&self.to_project_data())
    }

    pub fn load_project_json_str(&mut self, json_text: &str) -> Result<(), String> {
        let proj = parse_project_json(json_text)?;
        self.push_undo();
        self.width = proj.width;
        self.height = proj.height;
        self.fps = proj.fps;
        self.loop_playback = proj.loop_playback;
        self.onion_skin = proj.onion_skin;
        self.bg_color = proj.bg_color;
        self.layers = proj.layers;
        self.frames = proj.frames;
        self.current_frame = 0;
        self.timeline_scroll = 0;
        self.selected = None;
        self.playing = false;

        // Advance next_id & next_track_id past loaded shapes
        let mut max_id = 1000u32;
        let mut max_tid = 500u32;
        for f in &self.frames {
            for li in 0..LAYER_COUNT {
                for sh in &f.layers[li] {
                    max_id = max_id.max(sh.id + 1);
                    max_tid = max_tid.max(sh.track_id + 1);
                }
            }
        }
        self.next_id = max_id;
        self.next_track_id = max_tid;
        self.dirty = false;
        self.status = format!("Loaded project ({} frames @ {} FPS)", self.frames.len(), self.fps);
        Ok(())
    }

    pub fn render_gif_bytes(&self) -> Option<Vec<u8>> {
        export_animated_gif_bytes(
            self.width as u32,
            self.height as u32,
            self.bg_color,
            &self.frames,
            &self.layers,
            self.fps,
            self.loop_playback,
        )
    }

    pub fn render_svg_string(&self) -> String {
        export_animated_svg_string(
            self.width,
            self.height,
            self.bg_color,
            &self.frames,
            &self.layers,
            self.fps,
            self.loop_playback,
        )
    }

    pub fn render_spritesheet_png(&self) -> Option<(u32, u32, u32, u32, Vec<u8>)> {
        export_spritesheet_png_bytes(
            self.width as u32,
            self.height as u32,
            self.bg_color,
            &self.frames,
            &self.layers,
            self.loop_playback,
        )
    }

    pub fn save_project_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.normalized_project_path();
        let json = self.serialize_project_json();
        fs.write_file(&path, json.as_bytes())?;
        self.file_path = path.clone();
        self.dirty = false;
        self.status = format!("Saved {} ({} B)", path, json.len());
        Ok(path)
    }

    pub fn load_project_from_fs(&mut self, fs: &dyn FsBackend) -> Result<String, String> {
        let path = self.normalized_project_path();
        let bytes = fs.read_file(&path, 4 * 1024 * 1024)?;
        let text = core::str::from_utf8(&bytes).map_err(|_| String::from("Invalid UTF-8 in project"))?;
        self.load_project_json_str(text)?;
        self.file_path = path.clone();
        Ok(path)
    }

    pub fn export_gif_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.gif_export_path();
        let bytes = self
            .render_gif_bytes()
            .ok_or_else(|| String::from("GIF render failed"))?;
        fs.write_file(&path, &bytes)?;
        self.status = format!("Exported GIF89a {} ({} KB)", path, bytes.len() / 1024);
        Ok(path)
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.svg_export_path();
        let svg = self.render_svg_string();
        fs.write_file(&path, svg.as_bytes())?;
        self.status = format!("Exported Animated SVG {} ({} B)", path, svg.len());
        Ok(path)
    }

    pub fn export_spritesheet_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.spritesheet_export_path();
        let (w, h, cols, rows, bytes) = self
            .render_spritesheet_png()
            .ok_or_else(|| String::from("Spritesheet render failed"))?;
        fs.write_file(&path, &bytes)?;
        self.status = format!("Exported Spritesheet {} ({w}x{h}, {cols}x{rows})", path);
        Ok(path)
    }
}
