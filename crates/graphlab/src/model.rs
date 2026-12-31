//! GraphLab document state, 4 curated calculus presets, 24-level Undo/Redo,
//! and lossless `.graph.json` workspace serialization.

use alloc::{format, string::String, vec::Vec};
use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger, NID_APP_CTL};
use studio_io::FsBackend;

#[cfg(target_os = "none")]
#[inline]
pub fn now_ms() -> u64 {
    userlib::syscall::clock_ns() / 1_000_000
}

#[cfg(not(target_os = "none"))]
#[inline]
pub fn now_ms() -> u64 {
    0
}

use crate::calculus::{compute_analysis, AnalysisSummary};
use crate::expr::{parse_expr, CompiledExpr, EvalEnv, ParseError};
use crate::fixed::{
    fmt_q16, fmt_q16_compact, from_centi, from_int, parse_q16, q_cos, q_mul, q_sin, HALF, ONE, PI,
    Q16, TWO_PI,
};
use crate::layout::{EXPR_SLOTS, PARAM_COUNT, PRESET_COUNT};

pub const MAX_UNDO: usize = 24;

pub const DEFAULT_PROJECT_PATH: &str = "/home/workspace.graph.json";
pub const EXPORT_SVG_PATH: &str = "/home/graph.svg";
pub const EXPORT_PNG_PATH: &str = "/home/graph.png";
pub const EXPORT_PDF_PATH: &str = "/home/graph_sheet.pdf";

pub const PARAM_MIN: Q16 = -5 * ONE;
pub const PARAM_MAX: Q16 = 5 * ONE;
pub const PARAM_STEP: Q16 = ONE / 4; // 0.25

pub const EXPR_COLORS: [(u8, u8, u8); EXPR_SLOTS] = [
    (34, 211, 238),  // f1: Cyan (#22D3EE)
    (245, 158, 11),  // f2: Amber (#F59E0B)
    (236, 72, 153),  // f3: Magenta (#EC4899)
    (16, 185, 129),  // f4: Emerald (#10B981)
];

pub const PRESET_NAMES: [&str; PRESET_COUNT] = [
    "Trig & Parabola",
    "Damped Wave",
    "Polar Rose",
    "Log & Exp",
];

pub const PARAM_NAMES: [&str; PARAM_COUNT] = ["a", "b", "c"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoordMode {
    Cartesian,
    Polar,
}

impl CoordMode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Cartesian => "Cartesian y=f(x)",
            Self::Polar => "Polar r=f(t)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Cartesian => "y=f(x)",
            Self::Polar => "r=f(t)",
        }
    }

    pub const fn var_name(self) -> &'static str {
        match self {
            Self::Cartesian => "x",
            Self::Polar => "t",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    Expr(usize),
    FilePath,
}

#[derive(Debug, Clone)]
pub struct ExprSlot {
    pub text: String,
    pub visible: bool,
    pub color: (u8, u8, u8),
    pub compiled: Result<CompiledExpr, ParseError>,
}

impl ExprSlot {
    pub fn new(text: &str, visible: bool, color: (u8, u8, u8)) -> Self {
        let compiled = parse_expr(text);
        Self {
            text: String::from(text),
            visible,
            color,
            compiled,
        }
    }

    pub fn set_text(&mut self, text: String) {
        self.compiled = parse_expr(&text);
        self.text = text;
    }

    pub fn expr(&self) -> Option<&CompiledExpr> {
        self.compiled.as_ref().ok()
    }
}

#[derive(Debug, Clone)]
pub struct GraphSnapshot {
    pub mode: CoordMode,
    pub preset_idx: Option<usize>,
    pub expr_texts: [String; EXPR_SLOTS],
    pub expr_visible: [bool; EXPR_SLOTS],
    pub params: [Q16; PARAM_COUNT],
    pub x_min: Q16,
    pub x_max: Q16,
    pub y_min: Q16,
    pub y_max: Q16,
    pub active_fn: usize,
    pub trace_x: Q16,
    pub int_a: Q16,
    pub int_b: Q16,
    pub show_grid: bool,
    pub show_axes: bool,
    pub show_tangent: bool,
    pub show_integral: bool,
    pub show_points: bool,
}

pub struct GraphDocument {
    pub mode: CoordMode,
    pub preset_idx: Option<usize>,
    pub slots: [ExprSlot; EXPR_SLOTS],
    pub params: [Q16; PARAM_COUNT],
    pub x_min: Q16,
    pub x_max: Q16,
    pub y_min: Q16,
    pub y_max: Q16,
    pub active_fn: usize,
    pub trace_x: Q16,
    pub int_a: Q16,
    pub int_b: Q16,
    pub show_grid: bool,
    pub show_axes: bool,
    pub show_tangent: bool,
    pub show_integral: bool,
    pub show_points: bool,
    pub focus: FocusField,
    pub file_path: String,
    pub status: String,
    pub cursor_world: Option<(Q16, Q16)>,
    pub analysis: AnalysisSummary,
    pub sem_log: SemanticLogger,
    undo_stack: Vec<GraphSnapshot>,
    redo_stack: Vec<GraphSnapshot>,
}

impl GraphDocument {
    /// Initialize on the curated 3-Function Calculus Showcase (`Trig & Parabola`).
    pub fn new() -> Self {
        let mut sem_log = SemanticLogger::new("graphlab");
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
            "graphlab",
            "mode=Cartesian preset=Trig & Parabola",
        );
        let mut doc = Self {
            mode: CoordMode::Cartesian,
            preset_idx: Some(0),
            slots: [
                ExprSlot::new("a*sin(b*x)", true, EXPR_COLORS[0]),
                ExprSlot::new("0.25*x^2 - c", true, EXPR_COLORS[1]),
                ExprSlot::new("cos(x) + 0.5*x", true, EXPR_COLORS[2]),
                ExprSlot::new("0.4*cos(2*x)", false, EXPR_COLORS[3]),
            ],
            params: [ONE, ONE, ONE],
            x_min: from_centi(-540),
            x_max: from_centi(540),
            y_min: from_int(-3),
            y_max: from_int(3),
            active_fn: 0,
            trace_x: ONE,
            int_a: 0,
            int_b: from_centi(314),
            show_grid: true,
            show_axes: true,
            show_tangent: true,
            show_integral: true,
            show_points: true,
            focus: FocusField::None,
            file_path: String::from(DEFAULT_PROJECT_PATH),
            status: String::from("Ready — Trig & Parabola Calculus Showcase"),
            cursor_world: None,
            analysis: AnalysisSummary::default(),
            sem_log,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.recompute_analysis();
        doc
    }

    pub fn snapshot(&self) -> GraphSnapshot {
        GraphSnapshot {
            mode: self.mode,
            preset_idx: self.preset_idx,
            expr_texts: [
                self.slots[0].text.clone(),
                self.slots[1].text.clone(),
                self.slots[2].text.clone(),
                self.slots[3].text.clone(),
            ],
            expr_visible: [
                self.slots[0].visible,
                self.slots[1].visible,
                self.slots[2].visible,
                self.slots[3].visible,
            ],
            params: self.params,
            x_min: self.x_min,
            x_max: self.x_max,
            y_min: self.y_min,
            y_max: self.y_max,
            active_fn: self.active_fn,
            trace_x: self.trace_x,
            int_a: self.int_a,
            int_b: self.int_b,
            show_grid: self.show_grid,
            show_axes: self.show_axes,
            show_tangent: self.show_tangent,
            show_integral: self.show_integral,
            show_points: self.show_points,
        }
    }

    fn apply_snapshot(&mut self, snap: GraphSnapshot) {
        self.mode = snap.mode;
        self.preset_idx = snap.preset_idx;
        for i in 0..EXPR_SLOTS {
            self.slots[i].set_text(snap.expr_texts[i].clone());
            self.slots[i].visible = snap.expr_visible[i];
        }
        self.params = snap.params;
        self.x_min = snap.x_min;
        self.x_max = snap.x_max;
        self.y_min = snap.y_min;
        self.y_max = snap.y_max;
        self.active_fn = snap.active_fn.min(EXPR_SLOTS - 1);
        self.trace_x = snap.trace_x;
        self.int_a = snap.int_a;
        self.int_b = snap.int_b;
        self.show_grid = snap.show_grid;
        self.show_axes = snap.show_axes;
        self.show_tangent = snap.show_tangent;
        self.show_integral = snap.show_integral;
        self.show_points = snap.show_points;
        self.recompute_analysis();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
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
        self.redo_stack.push(self.snapshot());
        self.apply_snapshot(prev);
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
        self.undo_stack.push(self.snapshot());
        self.apply_snapshot(next);
        self.status = format!("Redo ({} left)", self.redo_stack.len());
        true
    }

    pub fn recompute_analysis(&mut self) {
        let active_expr = self.slots[self.active_fn].expr();
        let f1_vis = if self.slots[0].visible {
            self.slots[0].expr()
        } else {
            None
        };
        let f2_vis = if self.slots[1].visible {
            self.slots[1].expr()
        } else {
            None
        };
        self.analysis = compute_analysis(
            active_expr,
            f1_vis,
            f2_vis,
            self.mode == CoordMode::Polar,
            self.x_min,
            self.x_max,
            self.y_min,
            self.y_max,
            self.trace_x,
            self.int_a,
            self.int_b,
            self.params[0],
            self.params[1],
            self.params[2],
        );
    }

    pub fn load_preset(&mut self, idx: usize) {
        let idx = idx % PRESET_COUNT;
        self.push_undo();
        self.preset_idx = Some(idx);
        match idx {
            0 => {
                // Trig & Parabola — Default 3-Function Calculus Showcase
                self.mode = CoordMode::Cartesian;
                self.slots[0].set_text(String::from("a*sin(b*x)"));
                self.slots[0].visible = true;
                self.slots[1].set_text(String::from("0.25*x^2 - c"));
                self.slots[1].visible = true;
                self.slots[2].set_text(String::from("cos(x) + 0.5*x"));
                self.slots[2].visible = true;
                self.slots[3].set_text(String::from("0.4*cos(2*x)"));
                self.slots[3].visible = false;
                self.params = [ONE, ONE, ONE];
                self.x_min = from_centi(-540);
                self.x_max = from_centi(540);
                self.y_min = from_int(-3);
                self.y_max = from_int(3);
                self.active_fn = 0;
                self.trace_x = ONE;
                self.int_a = 0;
                self.int_b = from_centi(314);
                self.show_tangent = true;
                self.show_integral = true;
                self.show_points = true;
            }
            1 => {
                // Damped Wave
                self.mode = CoordMode::Cartesian;
                self.slots[0].set_text(String::from("a*exp(-0.35*x)*cos(b*x)"));
                self.slots[0].visible = true;
                self.slots[1].set_text(String::from("a*exp(-0.35*x)"));
                self.slots[1].visible = true;
                self.slots[2].set_text(String::from("-a*exp(-0.35*x)"));
                self.slots[2].visible = true;
                self.slots[3].set_text(String::from("c*sin(x)"));
                self.slots[3].visible = false;
                self.params = [from_int(2), from_int(3), from_centi(50)];
                self.x_min = from_centi(-100);
                self.x_max = from_centi(800);
                self.y_min = from_centi(-250);
                self.y_max = from_centi(250);
                self.active_fn = 0;
                self.trace_x = from_centi(150);
                self.int_a = 0;
                self.int_b = from_centi(628);
                self.show_tangent = true;
                self.show_integral = true;
                self.show_points = true;
            }
            2 => {
                // Polar Rose
                self.mode = CoordMode::Polar;
                self.slots[0].set_text(String::from("a*cos(b*t)"));
                self.slots[0].visible = true;
                self.slots[1].set_text(String::from("1 + c*cos(t)"));
                self.slots[1].visible = true;
                self.slots[2].set_text(String::from("0.28*t"));
                self.slots[2].visible = true;
                self.slots[3].set_text(String::from("1.5"));
                self.slots[3].visible = false;
                self.params = [from_int(2), from_int(3), from_centi(80)];
                self.x_min = from_centi(-450);
                self.x_max = from_centi(450);
                self.y_min = from_centi(-250);
                self.y_max = from_centi(250);
                self.active_fn = 0;
                self.trace_x = from_centi(78);
                self.int_a = 0;
                self.int_b = PI;
                self.show_tangent = true;
                self.show_integral = true;
                self.show_points = false;
            }
            _ => {
                // Log & Exp
                self.mode = CoordMode::Cartesian;
                self.slots[0].set_text(String::from("a*ln(x + c)"));
                self.slots[0].visible = true;
                self.slots[1].set_text(String::from("exp(b*x) - 1.5"));
                self.slots[1].visible = true;
                self.slots[2].set_text(String::from("sqrt(abs(x))"));
                self.slots[2].visible = true;
                self.slots[3].set_text(String::from("tan(0.5*x)"));
                self.slots[3].visible = false;
                self.params = [from_centi(125), from_centi(50), ONE];
                self.x_min = from_centi(-300);
                self.x_max = from_centi(600);
                self.y_min = from_centi(-250);
                self.y_max = from_centi(250);
                self.active_fn = 0;
                self.trace_x = ONE;
                self.int_a = 0;
                self.int_b = from_int(3);
                self.show_tangent = true;
                self.show_integral = true;
                self.show_points = true;
            }
        }
        self.focus = FocusField::None;
        self.recompute_analysis();
        self.status = format!("Loaded preset: {}", PRESET_NAMES[idx]);
    }

    pub fn set_mode(&mut self, mode: CoordMode) {
        if self.mode == mode {
            return;
        }
        self.push_undo();
        self.mode = mode;
        if mode == CoordMode::Polar {
            self.trace_x = self.trace_x.clamp(0, TWO_PI);
            self.int_a = 0;
            self.int_b = PI;
        }
        self.recompute_analysis();
        self.status = format!("Mode: {}", mode.label());
    }

    pub fn set_expr(&mut self, idx: usize, text: &str) {
        if idx >= EXPR_SLOTS {
            return;
        }
        self.push_undo();
        self.preset_idx = None;
        self.slots[idx].set_text(String::from(text));
        self.slots[idx].visible = true;
        self.recompute_analysis();
        match &self.slots[idx].compiled {
            Ok(_) => self.status = format!("Updated f{}: {}", idx + 1, self.slots[idx].text),
            Err(e) => {
                let err_msg = e.msg.clone();
                self.status = format!("f{} syntax: {}", idx + 1, err_msg);
                self.sem_log.log_error(
                    now_ms(),
                    48 + idx as u32,
                    "expr.parse",
                    &format!("f{}", idx + 1),
                    &err_msg,
                );
            }
        }
    }

    pub fn edit_expr_inline(&mut self, idx: usize, text: String) {
        if idx >= EXPR_SLOTS {
            return;
        }
        self.preset_idx = None;
        self.slots[idx].set_text(text);
        self.recompute_analysis();
    }

    pub fn toggle_expr_visible(&mut self, idx: usize) {
        if idx >= EXPR_SLOTS {
            return;
        }
        self.push_undo();
        self.slots[idx].visible = !self.slots[idx].visible;
        self.recompute_analysis();
        let st = if self.slots[idx].visible { "shown" } else { "hidden" };
        self.status = format!("f{} {}", idx + 1, st);
    }

    pub fn set_active_fn(&mut self, idx: usize) {
        if idx >= EXPR_SLOTS {
            return;
        }
        if self.active_fn != idx {
            self.push_undo();
            self.active_fn = idx;
            self.recompute_analysis();
        }
        self.status = format!("Active calculus target: f{}", idx + 1);
    }

    pub fn set_param(&mut self, idx: usize, val: Q16, record_undo: bool) {
        if idx >= PARAM_COUNT {
            return;
        }
        let clamped = val.clamp(PARAM_MIN, PARAM_MAX);
        if clamped == self.params[idx] {
            return;
        }
        if record_undo {
            self.push_undo();
        }
        self.params[idx] = clamped;
        self.recompute_analysis();
        self.status = format!("{} = {}", PARAM_NAMES[idx], fmt_q16(clamped, 2));
    }

    pub fn nudge_param(&mut self, idx: usize, delta: Q16) {
        if idx >= PARAM_COUNT {
            return;
        }
        let target = self.params[idx].saturating_add(delta);
        self.set_param(idx, target, true);
    }

    pub fn set_trace_x(&mut self, val: Q16, record_undo: bool) {
        let (lo, hi) = if self.mode == CoordMode::Polar {
            (0, TWO_PI)
        } else {
            (self.x_min, self.x_max)
        };
        let clamped = val.clamp(lo, hi);
        if record_undo && clamped != self.trace_x {
            self.push_undo();
        }
        self.trace_x = clamped;
        self.recompute_analysis();
        self.status = format!(
            "{}0 = {}",
            self.mode.var_name(),
            fmt_q16(self.trace_x, 2)
        );
    }

    pub fn nudge_trace(&mut self, sign: i64) {
        let step = if self.mode == CoordMode::Polar {
            PI / 12
        } else {
            ((self.x_max - self.x_min) / 24).max(ONE / 16)
        };
        let next = self.trace_x.saturating_add(step.saturating_mul(sign));
        self.set_trace_x(next, true);
    }

    pub fn set_integral_bounds(&mut self, a: Q16, b: Q16) {
        self.push_undo();
        self.int_a = a.clamp(-50 * ONE, 50 * ONE);
        self.int_b = b.clamp(-50 * ONE, 50 * ONE);
        self.recompute_analysis();
        self.status = format!(
            "Integral bounds: [{}, {}]",
            fmt_q16(self.int_a, 2),
            fmt_q16(self.int_b, 2)
        );
    }

    pub fn nudge_int_a(&mut self, delta: Q16) {
        self.set_integral_bounds(self.int_a.saturating_add(delta), self.int_b);
    }

    pub fn nudge_int_b(&mut self, delta: Q16) {
        self.set_integral_bounds(self.int_a, self.int_b.saturating_add(delta));
    }

    pub fn pan(&mut self, dx_frac_num: i64, dy_frac_num: i64, denom: i64) {
        let x_span = self.x_max - self.x_min;
        let y_span = self.y_max - self.y_min;
        let dx = ((x_span as i128 * dx_frac_num as i128) / (denom as i128)) as Q16;
        let dy = ((y_span as i128 * dy_frac_num as i128) / (denom as i128)) as Q16;
        self.push_undo();
        self.x_min = self.x_min.saturating_add(dx);
        self.x_max = self.x_max.saturating_add(dx);
        self.y_min = self.y_min.saturating_add(dy);
        self.y_max = self.y_max.saturating_add(dy);
        self.recompute_analysis();
        self.status = format!(
            "View [{}, {}] x [{}, {}]",
            fmt_q16_compact(self.x_min),
            fmt_q16_compact(self.x_max),
            fmt_q16_compact(self.y_min),
            fmt_q16_compact(self.y_max),
        );
    }

    /// Zoom around center: `zoom_in = true` scales spans by 4/5 (0.8x); `false` scales by 5/4 (1.25x).
    pub fn zoom(&mut self, zoom_in: bool) {
        let cx = self.x_min + ((self.x_max - self.x_min) >> 1);
        let cy = self.y_min + ((self.y_max - self.y_min) >> 1);
        let half_x = (self.x_max - self.x_min) >> 1;
        let half_y = (self.y_max - self.y_min) >> 1;
        let (num, den) = if zoom_in { (4i128, 5i128) } else { (5i128, 4i128) };
        let nhx = ((half_x as i128 * num) / den).clamp(HALF as i128 / 2, (200 * ONE) as i128) as Q16;
        let nhy = ((half_y as i128 * num) / den).clamp(HALF as i128 / 4, (120 * ONE) as i128) as Q16;
        self.push_undo();
        self.x_min = cx - nhx;
        self.x_max = cx + nhx;
        self.y_min = cy - nhy;
        self.y_max = cy + nhy;
        self.recompute_analysis();
        self.status = format!(
            "{} — X:[{}, {}]",
            if zoom_in { "Zoomed in" } else { "Zoomed out" },
            fmt_q16_compact(self.x_min),
            fmt_q16_compact(self.x_max)
        );
    }

    pub fn set_viewport(&mut self, x_min: Q16, x_max: Q16, y_min: Q16, y_max: Q16) -> bool {
        if x_min >= x_max || y_min >= y_max {
            return false;
        }
        self.push_undo();
        self.x_min = x_min.clamp(-200 * ONE, 200 * ONE);
        self.x_max = x_max.clamp(-200 * ONE, 200 * ONE);
        self.y_min = y_min.clamp(-120 * ONE, 120 * ONE);
        self.y_max = y_max.clamp(-120 * ONE, 120 * ONE);
        if self.x_min >= self.x_max || self.y_min >= self.y_max {
            self.undo();
            return false;
        }
        self.recompute_analysis();
        self.status = format!(
            "View [{}, {}] x [{}, {}]",
            fmt_q16_compact(self.x_min),
            fmt_q16_compact(self.x_max),
            fmt_q16_compact(self.y_min),
            fmt_q16_compact(self.y_max),
        );
        true
    }

    pub fn reset_view(&mut self) {
        self.push_undo();
        if self.mode == CoordMode::Polar {
            self.x_min = from_centi(-450);
            self.x_max = from_centi(450);
            self.y_min = from_centi(-250);
            self.y_max = from_centi(250);
        } else {
            self.x_min = from_centi(-540);
            self.x_max = from_centi(540);
            self.y_min = from_int(-3);
            self.y_max = from_int(3);
        }
        self.recompute_analysis();
        self.status = String::from("Reset viewport (1:1 aspect)");
    }

    pub fn fit_view_y(&mut self) {
        let mut lo = i64::MAX;
        let mut hi = i64::MIN;
        let samples = 120i64;
        for slot in &self.slots {
            if !slot.visible {
                continue;
            }
            let Some(expr) = slot.expr() else { continue };
            for i in 0..=samples {
                if self.mode == CoordMode::Polar {
                    let t = ((TWO_PI as i128 * i as i128) / samples as i128) as Q16;
                    if let Some(r) = expr.eval(EvalEnv::polar(t, self.params[0], self.params[1], self.params[2])) {
                        if r.abs() < 40 * ONE {
                            if let Some(py) = q_mul(r, q_sin(t)) {
                                lo = lo.min(py);
                                hi = hi.max(py);
                            }
                            if let Some(px) = q_mul(r, q_cos(t)) {
                                lo = lo.min(px);
                                hi = hi.max(px);
                            }
                        }
                    }
                } else {
                    let x = (self.x_min as i128
                        + ((self.x_max - self.x_min) as i128 * i as i128) / samples as i128)
                        as Q16;
                    if let Some(y) = expr.eval(EvalEnv::cartesian(
                        x,
                        self.params[0],
                        self.params[1],
                        self.params[2],
                    )) {
                        if y.abs() < 40 * ONE {
                            lo = lo.min(y);
                            hi = hi.max(y);
                        }
                    }
                }
            }
        }
        if lo < hi {
            self.push_undo();
            let pad = ((hi - lo) / 6).max(HALF);
            self.y_min = (lo - pad).max(-50 * ONE);
            self.y_max = (hi + pad).min(50 * ONE);
            if self.mode == CoordMode::Polar {
                // Keep 1.8:1 aspect ratio centered at 0
                let rmax = self.y_max.abs().max(self.y_min.abs()).max(ONE);
                self.y_min = -rmax;
                self.y_max = rmax;
                let xmax = ((rmax as i128 * 9) / 5) as Q16;
                self.x_min = -xmax;
                self.x_max = xmax;
            }
            self.recompute_analysis();
            self.status = format!(
                "Auto-fit Y:[{}, {}]",
                fmt_q16_compact(self.y_min),
                fmt_q16_compact(self.y_max)
            );
        } else {
            self.status = String::from("Fit: no finite samples");
        }
    }

    pub fn toggle_grid(&mut self) {
        self.push_undo();
        self.show_grid = !self.show_grid;
        self.status = format!("Grid {}", if self.show_grid { "ON" } else { "OFF" });
    }

    pub fn toggle_axes(&mut self) {
        self.push_undo();
        self.show_axes = !self.show_axes;
        self.status = format!("Axes {}", if self.show_axes { "ON" } else { "OFF" });
    }

    pub fn toggle_tangent(&mut self) {
        self.push_undo();
        self.show_tangent = !self.show_tangent;
        self.status = format!("Tangent line {}", if self.show_tangent { "ON" } else { "OFF" });
    }

    pub fn toggle_integral(&mut self) {
        self.push_undo();
        self.show_integral = !self.show_integral;
        self.status = format!(
            "Integral shade {}",
            if self.show_integral { "ON" } else { "OFF" }
        );
    }

    pub fn toggle_points(&mut self) {
        self.push_undo();
        self.show_points = !self.show_points;
        self.status = format!(
            "Key points {}",
            if self.show_points { "ON" } else { "OFF" }
        );
    }

    /// Serialize workspace to lossless `.graph.json`.
    pub fn to_graph_json(&self) -> String {
        let mode_str = match self.mode {
            CoordMode::Cartesian => "cartesian",
            CoordMode::Polar => "polar",
        };
        let mut exprs = Vec::with_capacity(EXPR_SLOTS);
        for s in &self.slots {
            exprs.push(format!(
                "    {{\"expr\": \"{}\", \"visible\": {}}}",
                json_escape(&s.text),
                if s.visible { "true" } else { "false" }
            ));
        }
        format!(
            "{{\n  \"format\": \"graphlab-v1\",\n  \"mode\": \"{mode_str}\",\n  \"viewport_q16\": [{}, {}, {}, {}],\n  \"params_q16\": [{}, {}, {}],\n  \"active_fn\": {},\n  \"trace_x_q16\": {},\n  \"int_a_q16\": {},\n  \"int_b_q16\": {},\n  \"grid\": {},\n  \"axes\": {},\n  \"tangent\": {},\n  \"integral\": {},\n  \"points\": {},\n  \"expressions\": [\n{}\n  ]\n}}\n",
            self.x_min,
            self.x_max,
            self.y_min,
            self.y_max,
            self.params[0],
            self.params[1],
            self.params[2],
            self.active_fn,
            self.trace_x,
            self.int_a,
            self.int_b,
            self.show_grid,
            self.show_axes,
            self.show_tangent,
            self.show_integral,
            self.show_points,
            exprs.join(",\n")
        )
    }

    /// Parse `.graph.json` back into this document (pushing undo first).
    pub fn load_graph_json(&mut self, json: &str) -> Result<(), String> {
        if !json.contains("\"graphlab-v1\"") {
            return Err(String::from("Unrecognized .graph.json format"));
        }
        let mode = match extract_json_string(json, "mode").as_deref() {
            Some("polar") => CoordMode::Polar,
            _ => CoordMode::Cartesian,
        };
        let vp = extract_json_i64_array(json, "viewport_q16")
            .filter(|v| v.len() == 4)
            .ok_or_else(|| String::from("Invalid viewport_q16"))?;
        if vp[0] >= vp[1] || vp[2] >= vp[3] {
            return Err(String::from("Degenerate viewport bounds"));
        }
        let params = extract_json_i64_array(json, "params_q16")
            .filter(|v| v.len() == 3)
            .ok_or_else(|| String::from("Invalid params_q16"))?;
        let active_fn = (extract_json_i64(json, "active_fn").unwrap_or(0) as usize).min(EXPR_SLOTS - 1);
        let trace_x = extract_json_i64(json, "trace_x_q16").unwrap_or(0);
        let int_a = extract_json_i64(json, "int_a_q16").unwrap_or(0);
        let int_b = extract_json_i64(json, "int_b_q16").unwrap_or(PI);
        let show_grid = extract_json_bool(json, "grid").unwrap_or(true);
        let show_axes = extract_json_bool(json, "axes").unwrap_or(true);
        let show_tangent = extract_json_bool(json, "tangent").unwrap_or(true);
        let show_integral = extract_json_bool(json, "integral").unwrap_or(true);
        let show_points = extract_json_bool(json, "points").unwrap_or(true);
        let exprs = extract_json_expressions(json);
        if exprs.is_empty() {
            return Err(String::from("Missing expressions array"));
        }

        self.push_undo();
        self.mode = mode;
        self.preset_idx = None;
        self.x_min = vp[0];
        self.x_max = vp[1];
        self.y_min = vp[2];
        self.y_max = vp[3];
        self.params = [
            params[0].clamp(PARAM_MIN, PARAM_MAX),
            params[1].clamp(PARAM_MIN, PARAM_MAX),
            params[2].clamp(PARAM_MIN, PARAM_MAX),
        ];
        self.active_fn = active_fn;
        self.trace_x = trace_x;
        self.int_a = int_a;
        self.int_b = int_b;
        self.show_grid = show_grid;
        self.show_axes = show_axes;
        self.show_tangent = show_tangent;
        self.show_integral = show_integral;
        self.show_points = show_points;
        for i in 0..EXPR_SLOTS {
            if let Some((txt, vis)) = exprs.get(i) {
                self.slots[i].set_text(txt.clone());
                self.slots[i].visible = *vis;
            } else {
                self.slots[i].set_text(String::new());
                self.slots[i].visible = false;
            }
        }
        self.recompute_analysis();
        Ok(())
    }

    pub fn save_project_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.trim().into()
        };
        let body = self.to_graph_json();
        if let Err(e) = fs.write_file(&path, body.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), 10, "project.save", &path, &e);
            return Err(e);
        }
        self.status = format!("Saved {} ({} B)", path, body.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.save",
            &path,
            &format!("{} B", body.len()),
        );
        Ok(())
    }

    pub fn load_project_from_fs<F: FsBackend>(&mut self, fs: &F) -> Result<(), String> {
        let path = if self.file_path.trim().is_empty() {
            String::from(DEFAULT_PROJECT_PATH)
        } else {
            self.file_path.trim().into()
        };
        let bytes = match fs.read_file(&path, 256 * 1024) {
            Ok(b) => b,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), 11, "project.load", &path, &e);
                return Err(e);
            }
        };
        let txt = match core::str::from_utf8(&bytes) {
            Ok(t) => t,
            Err(_) => {
                self.sem_log
                    .log_error(now_ms(), 11, "project.load", &path, "Invalid UTF-8");
                return Err(String::from("Invalid UTF-8"));
            }
        };
        if let Err(e) = self.load_graph_json(txt) {
            self.sem_log
                .log_error(now_ms(), 11, "project.load", &path, &e);
            return Err(e);
        }
        self.status = format!("Loaded {}", path);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "project.load",
            &path,
            &format!("{} B", bytes.len()),
        );
        Ok(())
    }

    pub fn export_svg_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let svg = crate::export::build_svg(self);
        if let Err(e) = fs.write_file(EXPORT_SVG_PATH, svg.as_bytes()) {
            self.sem_log
                .log_error(now_ms(), 13, "export.svg", EXPORT_SVG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} B)", EXPORT_SVG_PATH, svg.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.svg",
            EXPORT_SVG_PATH,
            &format!("{} B", svg.len()),
        );
        Ok(())
    }

    pub fn export_png_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let png = crate::export::build_png(self);
        if let Err(e) = fs.write_file(EXPORT_PNG_PATH, &png) {
            self.sem_log
                .log_error(now_ms(), 14, "export.png", EXPORT_PNG_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} B)", EXPORT_PNG_PATH, png.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.png",
            EXPORT_PNG_PATH,
            &format!("{} B", png.len()),
        );
        Ok(())
    }

    pub fn export_pdf_to_fs<F: FsBackend>(&mut self, fs: &mut F) -> Result<(), String> {
        let pdf = crate::export::build_pdf(self);
        if let Err(e) = fs.write_file(EXPORT_PDF_PATH, &pdf) {
            self.sem_log
                .log_error(now_ms(), 15, "export.pdf", EXPORT_PDF_PATH, &e);
            return Err(e);
        }
        self.status = format!("Exported {} ({} B)", EXPORT_PDF_PATH, pdf.len());
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "export.pdf",
            EXPORT_PDF_PATH,
            &format!("{} B", pdf.len()),
        );
        Ok(())
    }

    /// Parse comma/space-separated pair `"a,b"` for semantic interval setting.
    pub fn parse_and_set_integral_bounds(&mut self, arg: &str) -> bool {
        let mut parts = arg
            .trim()
            .trim_matches(|c| c == '[' || c == ']')
            .split(|c| c == ',' || c == ';' || c == ' ')
            .filter(|s| !s.is_empty());
        let (Some(sa), Some(sb)) = (parts.next(), parts.next()) else {
            return false;
        };
        let (Some(a), Some(b)) = (parse_q16(sa), parse_q16(sb)) else {
            return false;
        };
        self.set_integral_bounds(a, b);
        true
    }
}

// ============================================================================
// Lightweight no_std JSON helpers for `.graph.json`
// ============================================================================

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

fn find_key_value<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let pat = format!("\"{key}\"");
    let pos = json.find(&pat)?;
    let rest = &json[pos + pat.len()..];
    let colon = rest.find(':')?;
    Some(rest[colon + 1..].trim_start())
}

fn parse_json_str_at(s: &str) -> Option<(String, &str)> {
    let bytes = s.as_bytes();
    if *bytes.first()? != b'"' {
        return None;
    }
    let mut out = String::new();
    let mut i = 1usize;
    while i < bytes.len() {
        let ch = bytes[i];
        if ch == b'\\' && i + 1 < bytes.len() {
            i += 1;
            match bytes[i] {
                b'"' => out.push('"'),
                b'\\' => out.push('\\'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                other => out.push(other as char),
            }
            i += 1;
        } else if ch == b'"' {
            return Some((out, &s[i + 1..]));
        } else {
            let slice = &s[i..];
            let c = slice.chars().next()?;
            out.push(c);
            i += c.len_utf8();
        }
    }
    None
}

fn extract_json_string(json: &str, key: &str) -> Option<String> {
    let rest = find_key_value(json, key)?;
    parse_json_str_at(rest).map(|(s, _)| s)
}

fn extract_json_i64(json: &str, key: &str) -> Option<i64> {
    let rest = find_key_value(json, key)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '-'))
        .unwrap_or(rest.len());
    rest[..end].parse::<i64>().ok()
}

fn extract_json_bool(json: &str, key: &str) -> Option<bool> {
    let rest = find_key_value(json, key)?;
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

fn extract_json_i64_array(json: &str, key: &str) -> Option<Vec<i64>> {
    let rest = find_key_value(json, key)?;
    if !rest.starts_with('[') {
        return None;
    }
    let close = rest.find(']')?;
    let inner = &rest[1..close];
    let mut out = Vec::new();
    for item in inner.split(',') {
        let t = item.trim();
        if t.is_empty() {
            continue;
        }
        out.push(t.parse::<i64>().ok()?);
    }
    Some(out)
}

fn extract_json_expressions(json: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let Some(rest) = find_key_value(json, "expressions") else {
        return out;
    };
    let Some(start) = rest.find('[') else {
        return out;
    };
    let mut cur = &rest[start + 1..];
    while let Some(obj_s) = cur.find('{') {
        let after_s = &cur[obj_s + 1..];
        let Some(obj_e) = after_s.find('}') else {
            break;
        };
        let obj = &after_s[..obj_e];
        let txt = extract_json_string(obj, "expr").unwrap_or_default();
        let vis = extract_json_bool(obj, "visible").unwrap_or(true);
        out.push((txt, vis));
        cur = &after_s[obj_e + 1..];
        if out.len() >= EXPR_SLOTS {
            break;
        }
    }
    out
}
