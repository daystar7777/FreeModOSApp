//! CADStudio Pro — Precision 2D CAD document engine, millimeter camera (pan/zoom/fit),
//! 24-level Undo/Redo, drafting tools, OSNAP + ORTHO + Measure tool, DXF/SVG/PDF I/O,
//! and preloaded Mechanical Mounting Bracket & Workshop Bay Floor Plan technical drawing.

use alloc::{format, string::String, vec, vec::Vec};
use core::f64::consts::PI;

use app_semantic::{LogActor, LogKind, LogLevel, SemanticLogger};
use studio_io::FsBackend;

/// Cross-target timestamp in milliseconds (pure integer).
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

use crate::cad::{
    apply_ortho, distance_mm, entity_area_mm2, entity_bbox, entity_length_mm, find_osnap,
    hit_test_entity, is_layer_locked, is_layer_visible, norm_deg, polygon_area_shoelace,
    polyline_length_mm, translate_entity, BBox, CadEntity, CadLayer, EntityKind, LineType,
    OsnapConfig, Pt, SnapHit,
};
use crate::dxf::{parse_dxf, write_dxf};
use crate::export::{export_pdf, export_svg};

pub const MAX_UNDO: usize = 24;
pub const GRID_STEPS_MM: [f64; 5] = [1.0, 2.0, 5.0, 10.0, 25.0];

/// Active CAD drafting tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadTool {
    Select,
    Line,
    Polyline,
    Circle,
    Arc,
    Rect,
    Dimension,
    Text,
    Measure,
}

impl CadTool {
    pub const ALL: [Self; 9] = [
        Self::Select,
        Self::Line,
        Self::Polyline,
        Self::Circle,
        Self::Arc,
        Self::Rect,
        Self::Dimension,
        Self::Text,
        Self::Measure,
    ];

    pub const fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Select,
            1 => Self::Line,
            2 => Self::Polyline,
            3 => Self::Circle,
            4 => Self::Arc,
            5 => Self::Rect,
            6 => Self::Dimension,
            7 => Self::Text,
            8 => Self::Measure,
            _ => Self::Select,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Line => "Line",
            Self::Polyline => "Polyline",
            Self::Circle => "Circle",
            Self::Arc => "Arc",
            Self::Rect => "Rect",
            Self::Dimension => "Dimension",
            Self::Text => "Text",
            Self::Measure => "Measure",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Select => "Sel (S)",
            Self::Line => "Line (L)",
            Self::Polyline => "Pline (P)",
            Self::Circle => "Circ (C)",
            Self::Arc => "Arc (A)",
            Self::Rect => "Rect (R)",
            Self::Dimension => "Dim (D)",
            Self::Text => "Text (T)",
            Self::Measure => "Meas (M)",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Select => "S",
            Self::Line => "L",
            Self::Polyline => "P",
            Self::Circle => "C",
            Self::Arc => "A",
            Self::Rect => "R",
            Self::Dimension => "D",
            Self::Text => "T",
            Self::Measure => "M",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    LayersCad,
    Files,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    TextLabel,
    Filename,
}

/// 2D world-to-viewport camera (world: +X right, +Y up in mm; screen: +X right, +Y down in px).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// World point (mm) located at the center of the CAD viewport.
    pub center_x: f64,
    pub center_y: f64,
    /// Pixels per millimeter.
    pub px_per_mm: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center_x: 148.5,
            center_y: 105.0,
            px_per_mm: 1.80,
        }
    }
}

impl Camera {
    #[inline]
    pub fn world_to_screen(self, vp_left: i32, vp_top: i32, vp_w: i32, vp_h: i32, p: Pt) -> (f64, f64) {
        let cx = (vp_left as f64) + (vp_w as f64) * 0.5;
        let cy = (vp_top as f64) + (vp_h as f64) * 0.5;
        let sx = cx + (p.x - self.center_x) * self.px_per_mm;
        let sy = cy - (p.y - self.center_y) * self.px_per_mm;
        (sx, sy)
    }

    #[inline]
    pub fn screen_to_world(self, vp_left: i32, vp_top: i32, vp_w: i32, vp_h: i32, sx: f64, sy: f64) -> Pt {
        let cx = (vp_left as f64) + (vp_w as f64) * 0.5;
        let cy = (vp_top as f64) + (vp_h as f64) * 0.5;
        let s = self.px_per_mm.max(0.05);
        let wx = self.center_x + (sx - cx) / s;
        let wy = self.center_y - (sy - cy) / s;
        Pt::new(wx, wy)
    }

    /// Zoom around a world anchor point so the point stays fixed under cursor.
    pub fn zoom_at(&mut self, factor: f64, anchor_world: Pt) {
        let old = self.px_per_mm;
        let new_s = (old * factor).clamp(0.25, 40.0);
        if libm::fabs(new_s - old) < 1e-6 {
            return;
        }
        let ratio = old / new_s;
        self.center_x = anchor_world.x + (self.center_x - anchor_world.x) * ratio;
        self.center_y = anchor_world.y + (self.center_y - anchor_world.y) * ratio;
        self.px_per_mm = new_s;
    }

    pub fn zoom_percent(self) -> i32 {
        libm::round((self.px_per_mm / 1.80) * 100.0) as i32
    }
}

/// Live Measure tool result (distance, perimeter, closed polygon area in mm / mm²).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MeasureResult {
    pub points: Vec<Pt>,
    pub last_segment_mm: f64,
    pub total_length_mm: f64,
    pub closed_area_mm2: f64,
}

impl MeasureResult {
    pub fn clear(&mut self) {
        self.points.clear();
        self.last_segment_mm = 0.0;
        self.total_length_mm = 0.0;
        self.closed_area_mm2 = 0.0;
    }

    pub fn recompute(&mut self) {
        if self.points.len() >= 2 {
            let n = self.points.len();
            self.last_segment_mm = distance_mm(self.points[n - 2], self.points[n - 1]);
            self.total_length_mm = polyline_length_mm(&self.points, false);
        } else {
            self.last_segment_mm = 0.0;
            self.total_length_mm = 0.0;
        }
        if self.points.len() >= 3 {
            self.closed_area_mm2 = polygon_area_shoelace(&self.points);
        } else {
            self.closed_area_mm2 = 0.0;
        }
    }
}

#[derive(Debug, Clone)]
struct UndoSnapshot {
    layers: Vec<CadLayer>,
    entities: Vec<CadEntity>,
    active_layer: usize,
    selected: Option<u32>,
}

/// Complete CADStudio Pro document and interaction state.
pub struct CadDoc {
    pub title: String,
    pub layers: Vec<CadLayer>,
    pub entities: Vec<CadEntity>,
    pub active_layer: usize,
    pub next_id: u32,
    pub selected: Option<u32>,

    pub tool: CadTool,
    pub inspector_tab: InspectorTab,
    pub focus: FocusField,
    pub camera: Camera,

    pub osnap: OsnapConfig,
    pub show_grid: bool,
    pub grid_step_idx: usize,
    pub ortho: bool,

    /// Draft points accumulated while constructing an entity (Line, Polyline, Circle, Arc, Rect, Dim).
    pub draft_pts: Vec<Pt>,
    /// Live pointer position in world mm (snapped when applicable).
    pub cursor_world: Pt,
    /// Last active OSNAP hit for HUD rendering.
    pub last_snap: Option<SnapHit>,
    /// Live Measure tool state.
    pub measure: MeasureResult,

    /// Editable text / annotation string used by `Text` tool or editing selected `Text`/`Dimension`.
    pub text_input: String,
    /// Target DXF path in `/home`.
    pub file_path: String,
    pub home_files: Vec<String>,
    pub layer_scroll: usize,
    pub file_scroll: usize,
    pub dirty: bool,
    pub status: String,
    pub sem_log: SemanticLogger,

    undo_stack: Vec<UndoSnapshot>,
    redo_stack: Vec<UndoSnapshot>,
}

impl CadDoc {
    /// Construct a new `CadDoc` preloaded with the Mechanical Mounting Bracket & Workshop Bay Floor Plan showcase.
    pub fn new() -> Self {
        let mut doc = Self {
            title: String::from("Bracket & Bay Technical Sheet"),
            layers: Vec::new(),
            entities: Vec::new(),
            active_layer: 0,
            next_id: 1,
            selected: None,
            tool: CadTool::Select,
            inspector_tab: InspectorTab::LayersCad,
            focus: FocusField::None,
            camera: Camera::default(),
            osnap: OsnapConfig::default(),
            show_grid: true,
            grid_step_idx: 3, // 10.0 mm
            ortho: false,
            draft_pts: Vec::new(),
            cursor_world: Pt::new(148.5, 105.0),
            last_snap: None,
            measure: MeasureResult::default(),
            text_input: String::from("NOTE: TOL +/-0.1mm"),
            file_path: String::from("/home/drawing.dxf"),
            home_files: Vec::new(),
            layer_scroll: 0,
            file_scroll: 0,
            dirty: false,
            status: String::from("Ready — Mechanical Bracket & Floor Plan loaded (mm)"),
            sem_log: SemanticLogger::new("cadstudio"),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        };
        doc.load_showcase_drawing();
        doc.sem_log.record(
            now_ms(),
            app_semantic::NID_APP_CTL,
            0,
            LogKind::Lifecycle,
            LogLevel::Info,
            LogActor::App,
            false,
            true,
            "app.start",
            "cadstudio",
            &format!("layers={} entities={}", doc.layers.len(), doc.entities.len()),
        );
        doc
    }

    pub fn default_layers() -> Vec<CadLayer> {
        vec![
            CadLayer::new("0", 7, LineType::Continuous, 0.25),
            CadLayer::new("WALLS", 4, LineType::Continuous, 0.50),
            CadLayer::new("DIMENSIONS", 3, LineType::Continuous, 0.18),
            CadLayer::new("CENTERLINES", 1, LineType::Center, 0.18),
            CadLayer::new("ANNOTATIONS", 2, LineType::Continuous, 0.25),
        ]
    }

    fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        id
    }

    fn push_raw(&mut self, layer: &str, kind: EntityKind) -> u32 {
        let id = self.alloc_id();
        self.entities.push(CadEntity::new(id, layer, kind));
        id
    }

    /// Populate the crisp A4 (`297 x 210 mm`) Mechanical Mounting Bracket & Workshop Bay Floor Plan showcase.
    pub fn load_showcase_drawing(&mut self) {
        self.layers = Self::default_layers();
        self.entities.clear();
        self.next_id = 1;
        self.active_layer = 0;
        self.draft_pts.clear();
        self.measure.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.title = String::from("Bracket & Bay Technical Sheet");

        // --- A4 Sheet Outer Frame & ISO Title Block (Layer "0" + "ANNOTATIONS") ---
        self.push_raw("0", EntityKind::Rect { x: 5.0, y: 5.0, w: 287.0, h: 200.0 });
        self.push_raw("0", EntityKind::Rect { x: 164.0, y: 5.0, w: 128.0, h: 32.0 });
        self.push_raw("0", EntityKind::Line { p1: Pt::new(164.0, 21.0), p2: Pt::new(292.0, 21.0) });
        self.push_raw("0", EntityKind::Line { p1: Pt::new(236.0, 5.0), p2: Pt::new(236.0, 21.0) });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(168.0, 26.5),
            height: 3.6,
            rotation_deg: 0.0,
            content: String::from("CADSTUDIO PRO - BRACKET & BAY"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(168.0, 10.5),
            height: 3.0,
            rotation_deg: 0.0,
            content: String::from("UNITS: MM  SCALE 1:1"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(240.0, 10.5),
            height: 3.0,
            rotation_deg: 0.0,
            content: String::from("DWG-001  REV A"),
        });

        // Vertical divider between Fig.1 Mechanical Bracket and Fig.2 Floor Plan
        self.push_raw("CENTERLINES", EntityKind::Line {
            p1: Pt::new(158.0, 42.0),
            p2: Pt::new(158.0, 198.0),
        });

        // ====================================================================
        // FIG.1: PRECISION MECHANICAL MOUNTING BRACKET (x=31..151, y=60..160)
        // ====================================================================
        // Chamfered 8-vertex closed LWPOLYLINE outer flange silhouette (120 x 100 mm)
        let bracket_id = self.push_raw("0", EntityKind::LwPolyline {
            points: vec![
                Pt::new(41.0, 60.0),
                Pt::new(141.0, 60.0),
                Pt::new(151.0, 70.0),
                Pt::new(151.0, 150.0),
                Pt::new(141.0, 160.0),
                Pt::new(41.0, 160.0),
                Pt::new(31.0, 150.0),
                Pt::new(31.0, 70.0),
            ],
            closed: true,
        });

        // Main central machined bore (center = (91, 110), D=44mm -> R=22mm) + outer boss R=30mm
        let bore_c = Pt::new(91.0, 110.0);
        self.push_raw("0", EntityKind::Circle { center: bore_c, radius: 22.0 });
        self.push_raw("0", EntityKind::Circle { center: bore_c, radius: 30.0 });

        // 4x corner M8 bolt holes (R=5.0mm, pitch 90 x 70 mm)
        let bolt_centers = [
            Pt::new(46.0, 75.0),
            Pt::new(136.0, 75.0),
            Pt::new(136.0, 145.0),
            Pt::new(46.0, 145.0),
        ];
        for bc in bolt_centers {
            self.push_raw("0", EntityKind::Circle { center: bc, radius: 5.0 });
            // Mini crosshair centerlines for each bolt hole
            self.push_raw("CENTERLINES", EntityKind::Line {
                p1: Pt::new(bc.x - 8.0, bc.y),
                p2: Pt::new(bc.x + 8.0, bc.y),
            });
            self.push_raw("CENTERLINES", EntityKind::Line {
                p1: Pt::new(bc.x, bc.y - 8.0),
                p2: Pt::new(bc.x, bc.y + 8.0),
            });
        }

        // Top relief notch arc on upper flange
        self.push_raw("0", EntityKind::Arc {
            center: Pt::new(91.0, 160.0),
            radius: 12.0,
            start_deg: 180.0,
            end_deg: 360.0,
        });

        // Main bore primary centerlines & bolt pitch circle
        self.push_raw("CENTERLINES", EntityKind::Line {
            p1: Pt::new(25.0, 110.0),
            p2: Pt::new(155.0, 110.0),
        });
        self.push_raw("CENTERLINES", EntityKind::Line {
            p1: Pt::new(91.0, 52.0),
            p2: Pt::new(91.0, 168.0),
        });
        self.push_raw("CENTERLINES", EntityKind::Circle { center: bore_c, radius: 38.0 });

        // Linear CAD Dimensions for Bracket
        self.push_raw("DIMENSIONS", EntityKind::Dimension {
            p1: Pt::new(31.0, 60.0),
            p2: Pt::new(151.0, 60.0),
            offset: -14.0,
            label_override: None, // auto "120.0 mm"
        });
        self.push_raw("DIMENSIONS", EntityKind::Dimension {
            p1: Pt::new(31.0, 60.0),
            p2: Pt::new(31.0, 160.0),
            offset: 11.5,
            label_override: None, // auto "100.0 mm" (at x=19.5, strictly inside x=5..292)
        });
        self.push_raw("DIMENSIONS", EntityKind::Dimension {
            p1: Pt::new(46.0, 145.0),
            p2: Pt::new(136.0, 145.0),
            offset: 25.0,
            label_override: Some(String::from("PITCH 90.0 mm")),
        });

        // Mechanical annotations
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(31.0, 192.0),
            height: 4.2,
            rotation_deg: 0.0,
            content: String::from("FIG.1 MECHANICAL BRACKET"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(79.0, 114.0),
            height: 3.1,
            rotation_deg: 0.0,
            content: String::from("BORE D44"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(31.0, 22.0),
            height: 3.1,
            rotation_deg: 0.0,
            content: String::from("4x M8 THRU  MAT: AL-6061"),
        });

        // ====================================================================
        // FIG.2: ARCHITECTURAL WORKSHOP BAY FLOOR PLAN (x=162..266, y=58..172)
        // ====================================================================
        // Outer structural bay perimeter (104 x 114 mm at 1:50 = 5.2 x 5.7 m)
        self.push_raw("WALLS", EntityKind::Rect { x: 162.0, y: 58.0, w: 104.0, h: 114.0 });
        // Inner wall thickness lines (open LWPOLYLINE interior partition wall)
        self.push_raw("WALLS", EntityKind::LwPolyline {
            points: vec![
                Pt::new(162.0, 118.0),
                Pt::new(210.0, 118.0),
                Pt::new(210.0, 172.0),
            ],
            closed: false,
        });
        // CNC enclosure lower partition + door opening gap
        self.push_raw("WALLS", EntityKind::Line {
            p1: Pt::new(230.0, 118.0),
            p2: Pt::new(266.0, 118.0),
        });
        // Door leaf & 90-degree swing arc (hinge at (210, 118), R=20mm)
        self.push_raw("WALLS", EntityKind::Line {
            p1: Pt::new(210.0, 118.0),
            p2: Pt::new(210.0, 98.0),
        });
        self.push_raw("WALLS", EntityKind::Arc {
            center: Pt::new(210.0, 118.0),
            radius: 20.0,
            start_deg: 270.0,
            end_deg: 360.0,
        });
        // Workbench & CNC machine footprint rects
        self.push_raw("WALLS", EntityKind::Rect { x: 168.0, y: 132.0, w: 36.0, h: 32.0 });
        self.push_raw("WALLS", EntityKind::Rect { x: 226.0, y: 66.0, w: 34.0, h: 24.0 });
        // Structural grid centerlines
        self.push_raw("CENTERLINES", EntityKind::Line {
            p1: Pt::new(214.0, 52.0),
            p2: Pt::new(214.0, 178.0),
        });

        // Floor plan dimensions
        self.push_raw("DIMENSIONS", EntityKind::Dimension {
            p1: Pt::new(162.0, 172.0),
            p2: Pt::new(266.0, 172.0),
            offset: 9.0,
            label_override: Some(String::from("BAY 104.0 mm")),
        });
        self.push_raw("DIMENSIONS", EntityKind::Dimension {
            p1: Pt::new(266.0, 58.0),
            p2: Pt::new(266.0, 172.0),
            offset: -11.0,
            label_override: None, // auto "114.0 mm" (at x=277, strictly inside x=5..292)
        });

        // Floor plan labels
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(162.0, 192.0),
            height: 4.2,
            rotation_deg: 0.0,
            content: String::from("FIG.2 WORKSHOP BAY PLAN"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(172.0, 145.5),
            height: 3.0,
            rotation_deg: 0.0,
            content: String::from("CNC MILL"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(232.0, 75.5),
            height: 3.0,
            rotation_deg: 0.0,
            content: String::from("BENCH"),
        });
        self.push_raw("ANNOTATIONS", EntityKind::Text {
            pos: Pt::new(166.0, 75.5),
            height: 3.0,
            rotation_deg: 0.0,
            content: String::from("ASSEMBLY BAY"),
        });

        self.selected = Some(bracket_id);
        self.dirty = false;
        self.zoom_fit(584, 506);
        self.status = format!(
            "Loaded showcase: {} layers, {} entities (mm)",
            self.layers.len(),
            self.entities.len()
        );
    }

    /// Start a blank millimeter CAD sheet with the 5 standard CAD layers.
    pub fn new_blank_drawing(&mut self) {
        self.push_undo();
        self.layers = Self::default_layers();
        self.entities.clear();
        self.active_layer = 0;
        self.selected = None;
        self.draft_pts.clear();
        self.measure.clear();
        self.title = String::from("Untitled CAD Sheet");
        self.camera = Camera::default();
        self.dirty = true;
        self.status = String::from("New blank millimeter CAD sheet");
    }

    // ========================================================================
    // 24-level Undo / Redo
    // ========================================================================

    pub fn push_undo(&mut self) {
        let snap = UndoSnapshot {
            layers: self.layers.clone(),
            entities: self.entities.clone(),
            active_layer: self.active_layer,
            selected: self.selected,
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(snap);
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
        let cur = UndoSnapshot {
            layers: self.layers.clone(),
            entities: self.entities.clone(),
            active_layer: self.active_layer,
            selected: self.selected,
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(cur);
        self.layers = prev.layers;
        self.entities = prev.entities;
        self.active_layer = prev.active_layer.min(self.layers.len().saturating_sub(1));
        self.selected = prev.selected;
        self.draft_pts.clear();
        self.dirty = true;
        self.status = format!("Undo ({} steps left)", self.undo_stack.len());
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            self.status = String::from("Nothing to redo");
            return false;
        };
        let cur = UndoSnapshot {
            layers: self.layers.clone(),
            entities: self.entities.clone(),
            active_layer: self.active_layer,
            selected: self.selected,
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(cur);
        self.layers = next.layers;
        self.entities = next.entities;
        self.active_layer = next.active_layer.min(self.layers.len().saturating_sub(1));
        self.selected = next.selected;
        self.draft_pts.clear();
        self.dirty = true;
        self.status = format!("Redo ({} steps left)", self.redo_stack.len());
        true
    }

    // ========================================================================
    // Camera & Grid Controls
    // ========================================================================

    pub fn zoom_in(&mut self) {
        let c = Pt::new(self.camera.center_x, self.camera.center_y);
        self.camera.zoom_at(1.25, c);
        self.status = format!("Zoom {}% ({:.2} px/mm)", self.camera.zoom_percent(), self.camera.px_per_mm);
    }

    pub fn zoom_out(&mut self) {
        let c = Pt::new(self.camera.center_x, self.camera.center_y);
        self.camera.zoom_at(0.80, c);
        self.status = format!("Zoom {}% ({:.2} px/mm)", self.camera.zoom_percent(), self.camera.px_per_mm);
    }

    pub fn set_zoom_percent(&mut self, pct: i32) {
        let clamped = pct.clamp(15, 2200);
        self.camera.px_per_mm = ((clamped as f64) / 100.0 * 1.80).clamp(0.25, 40.0);
        self.status = format!(
            "Zoom {}% ({:.2} px/mm)",
            self.camera.zoom_percent(),
            self.camera.px_per_mm
        );
    }

    pub fn zoom_fit(&mut self, vp_w: i32, vp_h: i32) {
        let mut bb = BBox::EMPTY;
        for ent in &self.entities {
            if is_layer_visible(&self.layers, &ent.layer) {
                bb.merge(entity_bbox(ent));
            }
        }
        if !bb.is_valid() {
            self.camera = Camera::default();
            self.status = String::from("Zoom Fit (default A4 view)");
            return;
        }
        let w = bb.width().max(20.0);
        let h = bb.height().max(20.0);
        let sx = ((vp_w as f64) * 0.90) / w;
        let sy = ((vp_h as f64) * 0.90) / h;
        self.camera.px_per_mm = sx.min(sy).clamp(0.25, 40.0);
        let c = bb.center();
        self.camera.center_x = c.x;
        self.camera.center_y = c.y;
        self.status = format!("Zoom Fit: {}%", self.camera.zoom_percent());
    }

    pub fn pan_mm(&mut self, dx_mm: f64, dy_mm: f64) {
        self.camera.center_x += dx_mm;
        self.camera.center_y += dy_mm;
    }

    pub fn step_grid_size(&mut self, delta: i32) {
        let next = (self.grid_step_idx as i32 + delta).clamp(0, (GRID_STEPS_MM.len() - 1) as i32) as usize;
        self.grid_step_idx = next;
        self.osnap.grid_step_mm = GRID_STEPS_MM[next];
        self.status = format!("Grid step: {:.0} mm", self.osnap.grid_step_mm);
    }

    // ========================================================================
    // Layer Management
    // ========================================================================

    pub fn active_layer_name(&self) -> &str {
        self.layers
            .get(self.active_layer)
            .map(|l| l.name.as_str())
            .unwrap_or("0")
    }

    pub fn active_layer_locked(&self) -> bool {
        self.layers
            .get(self.active_layer)
            .map(|l| l.locked)
            .unwrap_or(false)
    }

    pub fn select_layer(&mut self, idx: usize) {
        if idx < self.layers.len() {
            self.active_layer = idx;
            let l = &self.layers[idx];
            self.status = format!(
                "Active Layer: {} (ACI {}, {}{})",
                l.name,
                l.aci_color,
                if l.visible { "Visible" } else { "Hidden" },
                if l.locked { ", Locked" } else { "" }
            );
        }
    }

    pub fn toggle_layer_visible(&mut self, idx: usize) {
        if idx < self.layers.len() {
            self.push_undo();
            self.layers[idx].visible = !self.layers[idx].visible;
            let name = self.layers[idx].name.clone();
            let vis = self.layers[idx].visible;
            self.dirty = true;
            self.status = format!("Layer '{}' {}", name, if vis { "SHOWN" } else { "HIDDEN" });
        }
    }

    pub fn toggle_layer_locked(&mut self, idx: usize) {
        if idx < self.layers.len() {
            self.push_undo();
            self.layers[idx].locked = !self.layers[idx].locked;
            let name = self.layers[idx].name.clone();
            let locked = self.layers[idx].locked;
            self.dirty = true;
            self.status = format!("Layer '{}' {}", name, if locked { "LOCKED" } else { "UNLOCKED" });
        }
    }

    pub fn add_layer(&mut self) {
        self.add_layer_named(None);
    }

    pub fn add_layer_named(&mut self, custom_name: Option<&str>) -> bool {
        if self.layers.len() >= 8 {
            self.status = String::from("Maximum 8 CAD layers reached");
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::NID_ADD_LAYER,
                "layer.add",
                "layers",
                "maximum 8 CAD layers reached",
            );
            return false;
        }
        self.push_undo();
        let n = self.layers.len();
        let aci_cycle = [5u8, 6, 30, 8, 9, 4, 3, 2];
        let aci = aci_cycle[n % aci_cycle.len()];
        let name = match custom_name {
            Some(s) if !s.trim().is_empty() => String::from(s.trim()),
            _ => format!("LAYER_{}", n),
        };
        self.layers.push(CadLayer::new(&name, aci, LineType::Continuous, 0.25));
        self.active_layer = self.layers.len() - 1;
        self.dirty = true;
        self.status = format!("Added layer '{}' (ACI {})", name, aci);
        true
    }

    pub fn resolve_layer_index(&self, spec: &str) -> Option<usize> {
        let s = spec.trim();
        if s.is_empty() {
            return None;
        }
        if let Ok(idx) = s.parse::<usize>() {
            return (idx < self.layers.len()).then_some(idx);
        }
        self.layers.iter().position(|l| l.name.eq_ignore_ascii_case(s))
    }

    pub fn scroll_layers(&mut self, delta: i32) {
        let max_scroll = self.layers.len().saturating_sub(crate::layout::MAX_VISIBLE_LAYERS);
        if delta < 0 {
            self.layer_scroll = self.layer_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.layer_scroll = (self.layer_scroll + delta as usize).min(max_scroll);
        }
    }

    pub fn scroll_files(&mut self, delta: i32) {
        let max_scroll = self.home_files.len().saturating_sub(crate::layout::MAX_VISIBLE_FILES);
        if delta < 0 {
            self.file_scroll = self.file_scroll.saturating_sub(delta.unsigned_abs() as usize);
        } else {
            self.file_scroll = (self.file_scroll + delta as usize).min(max_scroll);
        }
    }

    /// Programmatically insert a CAD entity (used by Semantic Control v3 commands).
    pub fn add_entity_checked(
        &mut self,
        layer_override: Option<&str>,
        kind: EntityKind,
    ) -> Result<u32, &'static str> {
        let target_layer = match layer_override {
            Some(name) if !name.trim().is_empty() => {
                let Some(idx) = self.resolve_layer_index(name) else {
                    return Err("unknown layer");
                };
                if self.layers[idx].locked {
                    let lname = self.layers[idx].name.clone();
                    self.status = format!("Cannot add entity: layer '{lname}' is LOCKED");
                    self.sem_log.log_error(
                        now_ms(),
                        crate::semantic::NID_VIEWPORT,
                        "entity.add",
                        &lname,
                        "layer is locked",
                    );
                    return Err("layer locked");
                }
                self.layers[idx].name.clone()
            }
            _ => {
                if self.active_layer_locked() {
                    let lname = String::from(self.active_layer_name());
                    self.status = format!("Cannot add entity: layer '{lname}' is LOCKED");
                    self.sem_log.log_error(
                        now_ms(),
                        crate::semantic::NID_VIEWPORT,
                        "entity.add",
                        &lname,
                        "layer is locked",
                    );
                    return Err("layer locked");
                }
                String::from(self.active_layer_name())
            }
        };
        let tname = kind.type_name();
        self.push_undo();
        let id = self.push_raw(&target_layer, kind);
        self.selected = Some(id);
        self.dirty = true;
        self.status = format!("Added {tname} #{id} on layer '{target_layer}'");
        Ok(id)
    }

    pub fn select_entity_by_id(&mut self, id: u32) -> bool {
        if let Some(ent) = self.entities.iter().find(|e| e.id == id).cloned() {
            self.selected = Some(id);
            if let EntityKind::Text { content, .. } = &ent.kind {
                self.text_input = content.clone();
            }
            self.status = format!("Selected {} #{} [{}]", ent.kind.type_name(), ent.id, ent.layer);
            true
        } else {
            false
        }
    }

    pub fn layer_entity_count(&self, layer_name: &str) -> usize {
        self.entities
            .iter()
            .filter(|e| e.layer.eq_ignore_ascii_case(layer_name))
            .count()
    }

    // ========================================================================
    // Snapping, Drafting, Selection & Entity Manipulation
    // ========================================================================

    /// Resolve raw world cursor coordinates through OSNAP (Endpoint/Midpoint/Center/Grid) and ORTHO 90° lock.
    pub fn snap_world_point(&mut self, raw: Pt) -> Pt {
        let tol_mm = (10.0 / self.camera.px_per_mm.max(0.2)).clamp(1.5, 18.0);
        let mut cfg = self.osnap;
        cfg.grid_snap = self.show_grid && self.osnap.grid_snap;

        let mut pt = raw;
        let hit = find_osnap(raw, tol_mm, &self.entities, &self.layers, cfg);
        if let Some(sh) = hit {
            pt = sh.point;
        }
        self.last_snap = hit;

        // Apply 90° ORTHO lock relative to last draft anchor (or last measure point)
        if self.ortho {
            let anchor = if self.tool == CadTool::Measure {
                self.measure.points.last().copied()
            } else {
                self.draft_pts.last().copied()
            };
            if let Some(a) = anchor {
                pt = apply_ortho(a, pt);
            }
        }
        self.cursor_world = pt;
        pt
    }

    pub fn selected_entity(&self) -> Option<&CadEntity> {
        let id = self.selected?;
        self.entities.iter().find(|e| e.id == id)
    }

    pub fn selected_summary(&self) -> (String, String) {
        if self.tool == CadTool::Measure && !self.measure.points.is_empty() {
            let l1 = format!(
                "Measure ({} pts)  Seg: {:.2} mm",
                self.measure.points.len(),
                self.measure.last_segment_mm
            );
            let l2 = if self.measure.points.len() >= 3 {
                format!(
                    "Perim: {:.2} mm  Area: {:.1} mm2",
                    self.measure.total_length_mm,
                    self.measure.closed_area_mm2
                )
            } else {
                format!("Dist: {:.2} mm (click 3+ pts for area)", self.measure.total_length_mm)
            };
            return (l1, l2);
        }
        if let Some(ent) = self.selected_entity() {
            let len = entity_length_mm(ent);
            let l1 = format!("{} #{}  Layer: {}", ent.kind.type_name(), ent.id, ent.layer);
            let l2 = if let Some(area) = entity_area_mm2(ent) {
                format!("L/P: {:.1} mm  Area: {:.1} mm2", len, area)
            } else {
                match &ent.kind {
                    EntityKind::Text { content, height, .. } => {
                        format!("H:{:.1}mm \"{}\"", height, content)
                    }
                    _ => format!("Length: {:.2} mm", len),
                }
            };
            (l1, l2)
        } else {
            (
                format!("Tool: {} | Layer: {}", self.tool.name(), self.active_layer_name()),
                String::from("Click entity to inspect or draft"),
            )
        }
    }

    pub fn set_text_input(&mut self, value: &str) {
        self.text_input = String::from(value);
        // If a Text or Dimension entity is selected on an unlocked layer, live-update it!
        if let Some(sel_id) = self.selected {
            if let Some(pos) = self.entities.iter().position(|e| e.id == sel_id) {
                let locked = is_layer_locked(&self.layers, &self.entities[pos].layer);
                if !locked {
                    match &self.entities[pos].kind {
                        EntityKind::Text { .. } | EntityKind::Dimension { .. } => {
                            self.push_undo();
                            match &mut self.entities[pos].kind {
                                EntityKind::Text { content, .. } => {
                                    *content = String::from(value);
                                }
                                EntityKind::Dimension { label_override, .. } => {
                                    let trimmed = value.trim();
                                    *label_override = if trimmed.is_empty() {
                                        None
                                    } else {
                                        Some(String::from(trimmed))
                                    };
                                }
                                _ => {}
                            }
                            self.dirty = true;
                            self.status = format!("Updated label: {}", value);
                            return;
                        }
                        _ => {}
                    }
                }
            }
        }
        self.status = format!("Text buffer: {}", value);
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(sel_id) = self.selected else {
            self.status = String::from("No entity selected to delete");
            return false;
        };
        let Some(idx) = self.entities.iter().position(|e| e.id == sel_id) else {
            self.selected = None;
            return false;
        };
        if is_layer_locked(&self.layers, &self.entities[idx].layer) {
            let lname = self.entities[idx].layer.clone();
            self.status = format!("Cannot delete: layer '{}' is LOCKED", lname);
            self.sem_log.log_error(
                now_ms(),
                crate::semantic::NID_DEL,
                "entity.delete",
                &lname,
                "layer is locked",
            );
            return false;
        }
        self.push_undo();
        let removed = self.entities.remove(idx);
        self.selected = self.entities.last().map(|e| e.id);
        self.dirty = true;
        self.status = format!("Deleted {} #{}", removed.kind.type_name(), removed.id);
        true
    }

    pub fn nudge_selected(&mut self, dx: f64, dy: f64) -> bool {
        let Some(sel_id) = self.selected else {
            return false;
        };
        let Some(idx) = self.entities.iter().position(|e| e.id == sel_id) else {
            return false;
        };
        if is_layer_locked(&self.layers, &self.entities[idx].layer) {
            self.status = format!("Layer '{}' is LOCKED", self.entities[idx].layer);
            return false;
        }
        self.push_undo();
        translate_entity(&mut self.entities[idx], dx, dy);
        self.dirty = true;
        self.status = format!("Moved #{} by ({:+.1}, {:+.1}) mm", sel_id, dx, dy);
        true
    }

    /// Handle a click in the CAD viewport at world point `raw_world`.
    pub fn handle_canvas_click(&mut self, raw_world: Pt) -> bool {
        let pt = self.snap_world_point(raw_world);

        if self.tool == CadTool::Select {
            let tol = (9.0 / self.camera.px_per_mm.max(0.2)).clamp(1.5, 14.0);
            if let Some(hit_id) = hit_test_entity(raw_world, tol, &self.entities, &self.layers) {
                self.selected = Some(hit_id);
                if let Some(ent) = self.selected_entity().cloned() {
                    if let EntityKind::Text { content, .. } = &ent.kind {
                        self.text_input = content.clone();
                    }
                    let len = entity_length_mm(&ent);
                    self.status = if let Some(area) = entity_area_mm2(&ent) {
                        format!(
                            "Selected {} #{} [{}] L={:.1}mm A={:.1}mm2",
                            ent.kind.type_name(),
                            ent.id,
                            ent.layer,
                            len,
                            area
                        )
                    } else {
                        format!(
                            "Selected {} #{} [{}] L={:.1}mm",
                            ent.kind.type_name(),
                            ent.id,
                            ent.layer,
                            len
                        )
                    };
                }
            } else {
                self.selected = None;
                self.status = format!("Deselected at ({:.1}, {:.1}) mm", pt.x, pt.y);
            }
            return true;
        }

        if self.tool == CadTool::Measure {
            self.measure.points.push(pt);
            self.measure.recompute();
            self.status = if self.measure.points.len() >= 3 {
                format!(
                    "Measure: Dist={:.2} mm | Perim={:.2} mm | Area={:.2} mm2",
                    self.measure.last_segment_mm,
                    self.measure.total_length_mm,
                    self.measure.closed_area_mm2
                )
            } else if self.measure.points.len() == 2 {
                format!("Measure: Distance = {:.2} mm (click more pts for area)", self.measure.last_segment_mm)
            } else {
                format!("Measure start: ({:.1}, {:.1}) mm — click next point", pt.x, pt.y)
            };
            return true;
        }

        // Drawing tools require an unlocked active layer
        if self.active_layer_locked() {
            self.status = format!("Cannot draw: layer '{}' is LOCKED", self.active_layer_name());
            return true;
        }

        let target_layer = match self.tool {
            CadTool::Dimension => {
                if self.layers.iter().any(|l| l.name == "DIMENSIONS" && !l.locked) {
                    String::from("DIMENSIONS")
                } else {
                    String::from(self.active_layer_name())
                }
            }
            CadTool::Text => {
                if self.layers.iter().any(|l| l.name == "ANNOTATIONS" && !l.locked) {
                    String::from("ANNOTATIONS")
                } else {
                    String::from(self.active_layer_name())
                }
            }
            _ => String::from(self.active_layer_name()),
        };

        match self.tool {
            CadTool::Line => {
                if self.draft_pts.is_empty() {
                    self.draft_pts.push(pt);
                    self.status = format!("LINE start ({:.1}, {:.1}) — click end point", pt.x, pt.y);
                } else {
                    let p1 = self.draft_pts.remove(0);
                    if p1.dist(pt) > 0.1 {
                        self.push_undo();
                        let id = self.push_raw(&target_layer, EntityKind::Line { p1, p2: pt });
                        self.selected = Some(id);
                        self.dirty = true;
                        self.status = format!("Added LINE #{id} (L={:.2} mm)", p1.dist(pt));
                    }
                }
            }
            CadTool::Polyline => {
                // Click near first vertex (>=3 points) closes the polyline!
                if self.draft_pts.len() >= 3 && self.draft_pts[0].dist(pt) <= 4.0 {
                    self.finish_polyline(true);
                } else {
                    self.draft_pts.push(pt);
                    self.status = format!(
                        "LWPOLYLINE {} pts — click next, start to close, or Enter to finish",
                        self.draft_pts.len()
                    );
                }
            }
            CadTool::Circle => {
                if self.draft_pts.is_empty() {
                    self.draft_pts.push(pt);
                    self.status = format!("CIRCLE center ({:.1}, {:.1}) — click radius point", pt.x, pt.y);
                } else {
                    let c = self.draft_pts.remove(0);
                    let r = c.dist(pt).max(1.0);
                    self.push_undo();
                    let id = self.push_raw(&target_layer, EntityKind::Circle { center: c, radius: r });
                    self.selected = Some(id);
                    self.dirty = true;
                    self.status = format!("Added CIRCLE #{id} (R={r:.2} mm, D={:.2} mm)", r * 2.0);
                }
            }
            CadTool::Arc => {
                self.draft_pts.push(pt);
                if self.draft_pts.len() == 1 {
                    self.status = format!("ARC center ({:.1}, {:.1}) — click start radius point", pt.x, pt.y);
                } else if self.draft_pts.len() == 2 {
                    self.status = String::from("ARC start set — click end angle point");
                } else {
                    let c = self.draft_pts[0];
                    let p_start = self.draft_pts[1];
                    let p_end = self.draft_pts[2];
                    self.draft_pts.clear();
                    let r = c.dist(p_start).max(1.0);
                    let sa = norm_deg(libm::atan2(p_start.y - c.y, p_start.x - c.x) * (180.0 / PI));
                    let ea = norm_deg(libm::atan2(p_end.y - c.y, p_end.x - c.x) * (180.0 / PI));
                    self.push_undo();
                    let id = self.push_raw(
                        &target_layer,
                        EntityKind::Arc { center: c, radius: r, start_deg: sa, end_deg: ea },
                    );
                    self.selected = Some(id);
                    self.dirty = true;
                    self.status = format!("Added ARC #{id} (R={r:.1}mm, {sa:.0}..{ea:.0} deg)");
                }
            }
            CadTool::Rect => {
                if self.draft_pts.is_empty() {
                    self.draft_pts.push(pt);
                    self.status = format!("RECT corner 1 ({:.1}, {:.1}) — click opposite corner", pt.x, pt.y);
                } else {
                    let a = self.draft_pts.remove(0);
                    let x = a.x.min(pt.x);
                    let y = a.y.min(pt.y);
                    let w = libm::fabs(pt.x - a.x).max(1.0);
                    let h = libm::fabs(pt.y - a.y).max(1.0);
                    self.push_undo();
                    let id = self.push_raw(&target_layer, EntityKind::Rect { x, y, w, h });
                    self.selected = Some(id);
                    self.dirty = true;
                    self.status = format!("Added RECT #{id} ({w:.1} x {h:.1} mm, A={:.1} mm2)", w * h);
                }
            }
            CadTool::Dimension => {
                if self.draft_pts.is_empty() {
                    self.draft_pts.push(pt);
                    self.status = format!("DIM point 1 ({:.1}, {:.1}) — click point 2", pt.x, pt.y);
                } else {
                    let p1 = self.draft_pts.remove(0);
                    if p1.dist(pt) > 0.5 {
                        self.push_undo();
                        let id = self.push_raw(
                            &target_layer,
                            EntityKind::Dimension { p1, p2: pt, offset: 14.0, label_override: None },
                        );
                        self.selected = Some(id);
                        self.dirty = true;
                        self.status = format!("Added DIMENSION #{id} ({:.1} mm)", p1.dist(pt));
                    }
                }
            }
            CadTool::Text => {
                let content = if self.text_input.trim().is_empty() {
                    String::from("CAD LABEL")
                } else {
                    self.text_input.clone()
                };
                self.push_undo();
                let id = self.push_raw(
                    &target_layer,
                    EntityKind::Text { pos: pt, height: 4.0, rotation_deg: 0.0, content: content.clone() },
                );
                self.selected = Some(id);
                self.dirty = true;
                self.status = format!("Added TEXT #{id} \"{}\"", content);
            }
            CadTool::Select | CadTool::Measure => {}
        }
        true
    }

    /// Finish an active multi-point `LwPolyline` draft (open or closed).
    pub fn finish_polyline(&mut self, closed: bool) -> bool {
        if self.draft_pts.len() < 2 {
            self.draft_pts.clear();
            return false;
        }
        let pts = core::mem::take(&mut self.draft_pts);
        let layer = String::from(self.active_layer_name());
        self.push_undo();
        let len = polyline_length_mm(&pts, closed);
        let id = self.push_raw(&layer, EntityKind::LwPolyline { points: pts, closed });
        self.selected = Some(id);
        self.dirty = true;
        self.status = format!(
            "Committed {} LWPOLYLINE #{id} (L={len:.1} mm)",
            if closed { "closed" } else { "open" }
        );
        true
    }

    /// Quick-insert a precision entity for the current tool (used by `+ Add Entity` button & semantic `Invoke`).
    pub fn add_quick_entity_for_tool(&mut self) -> bool {
        if self.tool == CadTool::Polyline && self.draft_pts.len() >= 2 {
            return self.finish_polyline(true);
        }
        if self.tool == CadTool::Measure {
            // Measure a 40x30 mm reference triangle if empty, or measure selected entity!
            if let Some(ent) = self.selected_entity().cloned() {
                let len = entity_length_mm(&ent);
                let area = entity_area_mm2(&ent).unwrap_or(0.0);
                self.status = format!(
                    "Measured {} #{}: L={:.2} mm, Area={:.2} mm2",
                    ent.kind.type_name(),
                    ent.id,
                    len,
                    area
                );
                return true;
            }
            self.measure.points = vec![
                Pt::new(40.0, 40.0),
                Pt::new(80.0, 40.0),
                Pt::new(80.0, 70.0),
            ];
            self.measure.recompute();
            self.status = format!(
                "Measure: Perim={:.1} mm, Area={:.1} mm2",
                self.measure.total_length_mm,
                self.measure.closed_area_mm2
            );
            return true;
        }
        if self.active_layer_locked() {
            self.status = format!("Cannot add entity: layer '{}' is LOCKED", self.active_layer_name());
            return false;
        }
        let c = Pt::new(
            libm::round(self.camera.center_x),
            libm::round(self.camera.center_y),
        );
        let layer = String::from(self.active_layer_name());
        self.push_undo();
        let kind = match self.tool {
            CadTool::Select | CadTool::Line => EntityKind::Line {
                p1: Pt::new(c.x - 25.0, c.y),
                p2: Pt::new(c.x + 25.0, c.y),
            },
            CadTool::Polyline => EntityKind::LwPolyline {
                points: vec![
                    Pt::new(c.x - 20.0, c.y - 10.0),
                    Pt::new(c.x + 20.0, c.y - 10.0),
                    Pt::new(c.x + 10.0, c.y + 15.0),
                    Pt::new(c.x - 10.0, c.y + 15.0),
                ],
                closed: true,
            },
            CadTool::Circle => EntityKind::Circle { center: c, radius: 15.0 },
            CadTool::Arc => EntityKind::Arc { center: c, radius: 18.0, start_deg: 0.0, end_deg: 180.0 },
            CadTool::Rect => EntityKind::Rect { x: c.x - 20.0, y: c.y - 12.0, w: 40.0, h: 24.0 },
            CadTool::Dimension => EntityKind::Dimension {
                p1: Pt::new(c.x - 25.0, c.y - 10.0),
                p2: Pt::new(c.x + 25.0, c.y - 10.0),
                offset: 14.0,
                label_override: None,
            },
            CadTool::Text => EntityKind::Text {
                pos: c,
                height: 4.0,
                rotation_deg: 0.0,
                content: if self.text_input.trim().is_empty() {
                    String::from("CAD NOTE")
                } else {
                    self.text_input.clone()
                },
            },
            CadTool::Measure => unreachable!(),
        };
        let target_layer = match kind {
            EntityKind::Dimension { .. } if self.layers.iter().any(|l| l.name == "DIMENSIONS" && !l.locked) => {
                String::from("DIMENSIONS")
            }
            EntityKind::Text { .. } if self.layers.iter().any(|l| l.name == "ANNOTATIONS" && !l.locked) => {
                String::from("ANNOTATIONS")
            }
            _ => layer,
        };
        let tname = kind.type_name();
        let id = self.push_raw(&target_layer, kind);
        self.selected = Some(id);
        self.dirty = true;
        self.status = format!("Added {tname} #{id} on layer '{target_layer}'");
        true
    }

    // ========================================================================
    // DXF / SVG / PDF Serialization & Filesystem I/O
    // ========================================================================

    pub fn serialize_dxf(&self) -> String {
        write_dxf(&self.layers, &self.entities)
    }

    pub fn serialize_svg(&self) -> String {
        export_svg(&self.title, &self.layers, &self.entities)
    }

    pub fn serialize_pdf(&self) -> Vec<u8> {
        export_pdf(&self.title, &self.layers, &self.entities)
    }

    pub fn normalized_dxf_path(&self) -> String {
        let p = self.file_path.trim();
        let base = if p.is_empty() { "/home/drawing.dxf" } else { p };
        if base.ends_with(".dxf") || base.ends_with(".DXF") {
            String::from(base)
        } else {
            format!("{base}.dxf")
        }
    }

    fn derived_export_path(&self, ext: &str) -> String {
        let dxf = self.normalized_dxf_path();
        if let Some(stem) = dxf.strip_suffix(".dxf").or_else(|| dxf.strip_suffix(".DXF")) {
            format!("{stem}.{ext}")
        } else {
            format!("{dxf}.{ext}")
        }
    }

    pub fn load_dxf_str(&mut self, src: &str, label: &str) -> Result<(), &'static str> {
        let parsed = parse_dxf(src)?;
        self.push_undo();
        self.layers = parsed.layers;
        self.entities = parsed.entities;
        self.next_id = self.entities.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.active_layer = 0;
        self.selected = self.entities.first().map(|e| e.id);
        self.draft_pts.clear();
        self.measure.clear();
        self.title = String::from(label);
        self.dirty = false;
        self.zoom_fit(584, 506);
        self.status = format!(
            "Loaded DXF ({}) '{}' — {} layers, {} entities",
            parsed.version,
            label,
            self.layers.len(),
            self.entities.len()
        );
        Ok(())
    }

    pub fn save_dxf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.normalized_dxf_path();
        if let Some(dir) = studio_io::parent_dir(&path) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let dxf = self.serialize_dxf();
        match fs.write_file(&path, dxf.as_bytes()) {
            Ok(()) => {
                self.file_path = path.clone();
                self.dirty = false;
                self.refresh_home_files(fs);
                self.status = format!("Saved DXF ({} B) -> {}", dxf.len(), path);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "dxf.save",
                    &path,
                    &format!("{} B", dxf.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_SAVE_DXF, "dxf.save", &path, &e);
                Err(e)
            }
        }
    }

    pub fn load_dxf_from_fs(&mut self, fs: &dyn FsBackend, path: &str) -> Result<(), String> {
        let raw = match fs.read_file(path, 4 * 1024 * 1024) {
            Ok(r) => r,
            Err(e) => {
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_LOAD_DXF, "dxf.load", path, &e);
                return Err(e);
            }
        };
        let text = match core::str::from_utf8(&raw) {
            Ok(t) => t,
            Err(_) => {
                let msg = String::from("DXF is not valid UTF-8/ASCII");
                self.sem_log
                    .log_error(now_ms(), crate::semantic::NID_LOAD_DXF, "dxf.load", path, &msg);
                return Err(msg);
            }
        };
        let fname = path.rsplit('/').next().unwrap_or(path);
        if let Err(e) = self.load_dxf_str(text, fname) {
            self.sem_log
                .log_error(now_ms(), crate::semantic::NID_LOAD_DXF, "dxf.load", path, e);
            return Err(String::from(e));
        }
        self.file_path = String::from(path);
        self.sem_log.log_file(
            now_ms(),
            LogActor::App,
            "dxf.load",
            path,
            &format!("{} ents", self.entities.len()),
        );
        Ok(())
    }

    pub fn export_svg_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.derived_export_path("svg");
        if let Some(dir) = studio_io::parent_dir(&path) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let svg = self.serialize_svg();
        match fs.write_file(&path, svg.as_bytes()) {
            Ok(()) => {
                self.status = format!("Exported SVG 1.1 ({} B) -> {}", svg.len(), path);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "svg.export",
                    &path,
                    &format!("{} B", svg.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(
                    now_ms(),
                    crate::semantic::NID_EXPORT_SVG,
                    "svg.export",
                    &path,
                    &e,
                );
                Err(e)
            }
        }
    }

    pub fn export_pdf_to_fs(&mut self, fs: &mut dyn FsBackend) -> Result<String, String> {
        let path = self.derived_export_path("pdf");
        if let Some(dir) = studio_io::parent_dir(&path) {
            let _ = fs.ensure_dir_tree(&dir);
        }
        let pdf = self.serialize_pdf();
        match fs.write_file(&path, &pdf) {
            Ok(()) => {
                self.status = format!("Exported Scale PDF 1.4 ({} B) -> {}", pdf.len(), path);
                self.sem_log.log_file(
                    now_ms(),
                    LogActor::App,
                    "pdf.export",
                    &path,
                    &format!("{} B", pdf.len()),
                );
                Ok(path)
            }
            Err(e) => {
                self.sem_log.log_error(
                    now_ms(),
                    crate::semantic::NID_EXPORT_PDF,
                    "pdf.export",
                    &path,
                    &e,
                );
                Err(e)
            }
        }
    }

    pub fn refresh_home_files(&mut self, fs: &dyn FsBackend) {
        self.home_files.clear();
        if let Ok(entries) = fs.list_dir("/home") {
            for f in entries {
                if f.is_dir {
                    continue;
                }
                let low = f.name.to_ascii_lowercase();
                if low.ends_with(".dxf") {
                    self.home_files.push(format!("/home/{}", f.name));
                }
            }
        }
        let max_scroll = self.home_files.len().saturating_sub(crate::layout::MAX_VISIBLE_FILES);
        if self.file_scroll > max_scroll {
            self.file_scroll = max_scroll;
        }
    }
}
