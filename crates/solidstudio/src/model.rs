//! Parametric 3D solid modeling kernel, watertight manifold mesh generators,
//! Feature Tree, CAD materials, engineering mass properties, and 16-level Undo/Redo.
//!
//! All geometry buffers live strictly on the heap (`Vec`) for 64 KiB bare-metal stack safety.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::math3d::{abs_f32, clamp_f32, sin_cos_f32, Aabb, Mat4, Vec3, PI, TAU};

pub const MAX_PARTS: usize = 32;
pub const MAX_UNDO: usize = 16;

// ============================================================================
// Engineering CAD Material Palette
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CadMaterial {
    pub name: &'static str,
    pub short: &'static str,
    pub rgb: [u8; 3],
    pub specular: u8, // 0..100
}

pub const MATERIALS: [CadMaterial; 8] = [
    CadMaterial { name: "Machined Steel", short: "Steel", rgb: [168, 184, 204], specular: 65 },
    CadMaterial { name: "Anodized Cobalt", short: "Cobalt", rgb: [64, 150, 236], specular: 55 },
    CadMaterial { name: "Titanium Slate", short: "Slate", rgb: [118, 134, 156], specular: 50 },
    CadMaterial { name: "Machined Brass", short: "Brass", rgb: [218, 176, 74], specular: 72 },
    CadMaterial { name: "Copper Alloy", short: "Copper", rgb: [216, 124, 78], specular: 68 },
    CadMaterial { name: "Emerald Alloy", short: "Emerald", rgb: [52, 194, 144], specular: 52 },
    CadMaterial { name: "Crimson Polymer", short: "Crimson", rgb: [222, 82, 96], specular: 38 },
    CadMaterial { name: "Ivory Ceramic", short: "Ivory", rgb: [224, 228, 236], specular: 44 },
];

// ============================================================================
// Triangle & Mesh Types
// ============================================================================

/// Bitmask for sharp/crease edges displayed cleanly in `Shaded + Edges` mode.
pub const EDGE_01: u8 = 1 << 0;
pub const EDGE_12: u8 = 1 << 1;
pub const EDGE_20: u8 = 1 << 2;
pub const EDGE_ALL: u8 = EDGE_01 | EDGE_12 | EDGE_20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tri {
    pub v: [Vec3; 3],
    pub n: Vec3,
    pub sharp: u8,
}

impl Tri {
    #[inline]
    pub fn new(v0: Vec3, v1: Vec3, v2: Vec3, sharp: u8) -> Self {
        let n = v1.sub(v0).cross(v2.sub(v0)).normalize();
        Self {
            v: [v0, v1, v2],
            n,
            sharp,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PartMesh {
    pub part_id: u32,
    pub name: String,
    pub color: [u8; 3],
    pub specular: u8,
    pub selected: bool,
    pub tris: Vec<Tri>,
}

/// Live CAD Mass Properties computed directly from visible triangle meshes (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassProperties {
    pub visible_parts: usize,
    pub total_parts: usize,
    pub triangle_count: usize,
    pub volume_mm3: f32,
    pub surface_area_mm2: f32,
    pub bbox: Aabb,
}

// ============================================================================
// Parametric Solid Primitives & Parts
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimitiveKind {
    Box,
    Cylinder,
    Sphere,
    Cone,
    Torus,
    HexPrism,
    Tube,
    Imported,
}

impl PrimitiveKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Box => "Box",
            Self::Cylinder => "Cylinder",
            Self::Sphere => "Sphere",
            Self::Cone => "Cone",
            Self::Torus => "Torus",
            Self::HexPrism => "HexPrism",
            Self::Tube => "Tube",
            Self::Imported => "Mesh",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            Self::Box => "BOX",
            Self::Cylinder => "CYL",
            Self::Sphere => "SPH",
            Self::Cone => "CON",
            Self::Torus => "TOR",
            Self::HexPrism => "HEX",
            Self::Tube => "TUB",
            Self::Imported => "IMP",
        }
    }

    /// Context-aware parameter labels for the 3 primary dimension fields (`dim_a`, `dim_b`, `dim_c`).
    pub const fn dim_labels(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Box => ("Width", "Height", "Depth"),
            Self::Cylinder => ("Radius", "Height", "Segs"),
            Self::Sphere => ("Radius", "Rings", "Segs"),
            Self::Cone => ("Base R1", "Height", "Top R2"),
            Self::Torus => ("Major R", "Minor r", "Segs"),
            Self::HexPrism => ("Radius", "Height", "Sides"),
            Self::Tube => ("Outer R", "Height", "Inner R"),
            Self::Imported => ("Scale X", "Scale Y", "Scale Z"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamField {
    DimA,
    DimB,
    DimC,
    PosX,
    PosY,
    PosZ,
    RotX,
    RotY,
    RotZ,
}

impl ParamField {
    pub const ALL: [ParamField; 9] = [
        Self::DimA,
        Self::DimB,
        Self::DimC,
        Self::PosX,
        Self::PosY,
        Self::PosZ,
        Self::RotX,
        Self::RotY,
        Self::RotZ,
    ];

    pub const fn short_name(self) -> &'static str {
        match self {
            Self::DimA => "W / R1",
            Self::DimB => "H / r",
            Self::DimC => "D / R2",
            Self::PosX => "Pos X",
            Self::PosY => "Pos Y",
            Self::PosZ => "Pos Z",
            Self::RotX => "Rot X",
            Self::RotY => "Rot Y",
            Self::RotZ => "Rot Z",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SolidPart {
    pub id: u32,
    pub name: String,
    pub kind: PrimitiveKind,
    /// Primary dimensions (mm, or scale factor for Imported):
    /// - Box: (Width, Height, Depth)
    /// - Cylinder: (Radius, Height, unused)
    /// - Sphere: (Radius, Rings, unused)
    /// - Cone: (Bottom R1, Height, Top R2)
    /// - Torus: (Major R, Minor r, unused)
    /// - HexPrism: (Radius, Height, unused)
    /// - Tube: (Outer R, Height, Inner R)
    /// - Imported: (ScaleX, ScaleY, ScaleZ) where 100.0 = 1.0x
    pub dim_a: f32,
    pub dim_b: f32,
    pub dim_c: f32,
    pub segments: u16,
    pub pos: [f32; 3],
    pub rot_deg: [f32; 3],
    pub material_idx: usize,
    pub visible: bool,
    pub imported_tris: Option<Vec<Tri>>,
}

impl SolidPart {
    pub fn default_primitive(id: u32, kind: PrimitiveKind, mat_idx: usize) -> Self {
        let (dim_a, dim_b, dim_c, segments, pos_y) = match kind {
            PrimitiveKind::Box => (24.0, 20.0, 24.0, 1, 10.0),
            PrimitiveKind::Cylinder => (16.0, 24.0, 0.0, 24, 12.0),
            PrimitiveKind::Sphere => (16.0, 12.0, 0.0, 20, 16.0),
            PrimitiveKind::Cone => (18.0, 26.0, 4.0, 24, 13.0),
            PrimitiveKind::Torus => (20.0, 5.0, 0.0, 24, 10.0),
            PrimitiveKind::HexPrism => (14.0, 20.0, 0.0, 6, 10.0),
            PrimitiveKind::Tube => (20.0, 24.0, 11.0, 24, 12.0),
            PrimitiveKind::Imported => (100.0, 100.0, 100.0, 1, 0.0),
        };
        Self {
            id,
            name: format!("{} {}", kind.label(), id),
            kind,
            dim_a,
            dim_b,
            dim_c,
            segments,
            pos: [0.0, pos_y, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            material_idx: mat_idx % MATERIALS.len(),
            visible: true,
            imported_tris: None,
        }
    }

    pub fn from_imported(id: u32, name: String, tris: Vec<Tri>, mat_idx: usize) -> Self {
        Self {
            id,
            name,
            kind: PrimitiveKind::Imported,
            dim_a: 100.0,
            dim_b: 100.0,
            dim_c: 100.0,
            segments: 1,
            pos: [0.0, 0.0, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            material_idx: mat_idx % MATERIALS.len(),
            visible: true,
            imported_tris: Some(tris),
        }
    }

    pub fn material(&self) -> CadMaterial {
        MATERIALS[self.material_idx % MATERIALS.len()]
    }

    pub fn param_value(&self, field: ParamField) -> f32 {
        match field {
            ParamField::DimA => self.dim_a,
            ParamField::DimB => self.dim_b,
            ParamField::DimC => match self.kind {
                PrimitiveKind::Cylinder | PrimitiveKind::Sphere | PrimitiveKind::Torus | PrimitiveKind::HexPrism => {
                    self.segments as f32
                }
                _ => self.dim_c,
            },
            ParamField::PosX => self.pos[0],
            ParamField::PosY => self.pos[1],
            ParamField::PosZ => self.pos[2],
            ParamField::RotX => self.rot_deg[0],
            ParamField::RotY => self.rot_deg[1],
            ParamField::RotZ => self.rot_deg[2],
        }
    }

    pub fn step_param(&mut self, field: ParamField, dir: i32) {
        let s = if dir >= 0 { 1.0 } else { -1.0 };
        match field {
            ParamField::DimA => {
                let step = if self.kind == PrimitiveKind::Imported { 10.0 } else { 2.0 };
                let (lo, hi) = if self.kind == PrimitiveKind::Imported {
                    (20.0, 400.0)
                } else {
                    (2.0, 120.0)
                };
                self.dim_a = clamp_f32(self.dim_a + s * step, lo, hi);
                // Keep Tube inner radius strictly smaller than outer radius
                if self.kind == PrimitiveKind::Tube && self.dim_c >= self.dim_a - 1.5 {
                    self.dim_c = (self.dim_a - 2.0).max(1.0);
                }
                // Keep Torus minor radius smaller than major radius
                if self.kind == PrimitiveKind::Torus && self.dim_b >= self.dim_a - 1.0 {
                    self.dim_b = (self.dim_a - 1.5).max(1.0);
                }
            }
            ParamField::DimB => match self.kind {
                PrimitiveKind::Sphere => {
                    self.dim_b = clamp_f32(self.dim_b + s * 2.0, 4.0, 24.0);
                }
                PrimitiveKind::Torus => {
                    let hi = (self.dim_a - 1.0).max(2.0);
                    self.dim_b = clamp_f32(self.dim_b + s * 1.0, 1.0, hi);
                }
                PrimitiveKind::Imported => {
                    self.dim_b = clamp_f32(self.dim_b + s * 10.0, 20.0, 400.0);
                }
                _ => {
                    self.dim_b = clamp_f32(self.dim_b + s * 2.0, 2.0, 140.0);
                }
            },
            ParamField::DimC => match self.kind {
                PrimitiveKind::Box => {
                    self.dim_c = clamp_f32(self.dim_c + s * 2.0, 2.0, 120.0);
                }
                PrimitiveKind::Cone => {
                    self.dim_c = clamp_f32(self.dim_c + s * 2.0, 0.0, 80.0);
                }
                PrimitiveKind::Tube => {
                    let hi = (self.dim_a - 1.5).max(1.0);
                    self.dim_c = clamp_f32(self.dim_c + s * 1.5, 1.0, hi);
                }
                PrimitiveKind::HexPrism => {
                    let next = (self.segments as i32 + dir).clamp(3, 12) as u16;
                    self.segments = next;
                }
                PrimitiveKind::Cylinder | PrimitiveKind::Sphere | PrimitiveKind::Torus => {
                    let next = (self.segments as i32 + dir * 4).clamp(6, 48) as u16;
                    self.segments = next;
                }
                PrimitiveKind::Imported => {
                    self.dim_c = clamp_f32(self.dim_c + s * 10.0, 20.0, 400.0);
                }
            },
            ParamField::PosX => self.pos[0] = clamp_f32(self.pos[0] + s * 4.0, -150.0, 150.0),
            ParamField::PosY => self.pos[1] = clamp_f32(self.pos[1] + s * 4.0, -100.0, 150.0),
            ParamField::PosZ => self.pos[2] = clamp_f32(self.pos[2] + s * 4.0, -150.0, 150.0),
            ParamField::RotX => self.rot_deg[0] = wrap_angle_deg(self.rot_deg[0] + s * 15.0),
            ParamField::RotY => self.rot_deg[1] = wrap_angle_deg(self.rot_deg[1] + s * 15.0),
            ParamField::RotZ => self.rot_deg[2] = wrap_angle_deg(self.rot_deg[2] + s * 15.0),
        }
    }

    /// Directly set a parameter value with domain clamping.
    pub fn set_param(&mut self, field: ParamField, value: f32) {
        if !value.is_finite() {
            return;
        }
        match field {
            ParamField::DimA => {
                let (lo, hi) = if self.kind == PrimitiveKind::Imported {
                    (20.0, 400.0)
                } else {
                    (2.0, 120.0)
                };
                self.dim_a = clamp_f32(value, lo, hi);
                if self.kind == PrimitiveKind::Tube && self.dim_c >= self.dim_a - 1.5 {
                    self.dim_c = (self.dim_a - 2.0).max(1.0);
                }
                if self.kind == PrimitiveKind::Torus && self.dim_b >= self.dim_a - 1.0 {
                    self.dim_b = (self.dim_a - 1.5).max(1.0);
                }
            }
            ParamField::DimB => match self.kind {
                PrimitiveKind::Sphere => self.dim_b = clamp_f32(value, 4.0, 24.0),
                PrimitiveKind::Torus => {
                    let hi = (self.dim_a - 1.0).max(2.0);
                    self.dim_b = clamp_f32(value, 1.0, hi);
                }
                PrimitiveKind::Imported => self.dim_b = clamp_f32(value, 20.0, 400.0),
                _ => self.dim_b = clamp_f32(value, 2.0, 140.0),
            },
            ParamField::DimC => match self.kind {
                PrimitiveKind::Box => self.dim_c = clamp_f32(value, 2.0, 120.0),
                PrimitiveKind::Cone => self.dim_c = clamp_f32(value, 0.0, 80.0),
                PrimitiveKind::Tube => {
                    let hi = (self.dim_a - 1.5).max(1.0);
                    self.dim_c = clamp_f32(value, 1.0, hi);
                }
                PrimitiveKind::HexPrism => {
                    self.segments = (value as i32).clamp(3, 12) as u16;
                }
                PrimitiveKind::Cylinder | PrimitiveKind::Sphere | PrimitiveKind::Torus => {
                    self.segments = (value as i32).clamp(6, 48) as u16;
                }
                PrimitiveKind::Imported => self.dim_c = clamp_f32(value, 20.0, 400.0),
            },
            ParamField::PosX => self.pos[0] = clamp_f32(value, -150.0, 150.0),
            ParamField::PosY => self.pos[1] = clamp_f32(value, -100.0, 150.0),
            ParamField::PosZ => self.pos[2] = clamp_f32(value, -150.0, 150.0),
            ParamField::RotX => self.rot_deg[0] = wrap_angle_deg(value),
            ParamField::RotY => self.rot_deg[1] = wrap_angle_deg(value),
            ParamField::RotZ => self.rot_deg[2] = wrap_angle_deg(value),
        }
    }

    /// Generate watertight, outward-wound world-space triangles for this part (heap-allocated).
    pub fn build_world_tris(&self) -> Vec<Tri> {
        let mut local = match self.kind {
            PrimitiveKind::Box => gen_box(self.dim_a, self.dim_b, self.dim_c),
            PrimitiveKind::Cylinder => gen_cylinder(self.dim_a, self.dim_b, self.segments.max(6) as usize),
            PrimitiveKind::Sphere => gen_sphere(
                self.dim_a,
                (self.dim_b as usize).clamp(4, 24),
                (self.segments as usize).clamp(6, 48),
            ),
            PrimitiveKind::Cone => gen_cone(
                self.dim_a,
                self.dim_c,
                self.dim_b,
                (self.segments as usize).clamp(6, 48),
            ),
            PrimitiveKind::Torus => gen_torus(
                self.dim_a,
                self.dim_b,
                (self.segments as usize).clamp(8, 48),
                12,
            ),
            PrimitiveKind::HexPrism => gen_prism(self.dim_a, self.dim_b, (self.segments as usize).clamp(3, 12)),
            PrimitiveKind::Tube => gen_tube(
                self.dim_a,
                self.dim_c.min(self.dim_a - 0.5).max(0.5),
                self.dim_b,
                (self.segments as usize).clamp(6, 48),
            ),
            PrimitiveKind::Imported => {
                let sx = self.dim_a / 100.0;
                let sy = self.dim_b / 100.0;
                let sz = self.dim_c / 100.0;
                if let Some(ref src) = self.imported_tris {
                    let mut scaled = Vec::with_capacity(src.len());
                    for t in src {
                        let v0 = Vec3::new(t.v[0].x * sx, t.v[0].y * sy, t.v[0].z * sz);
                        let v1 = Vec3::new(t.v[1].x * sx, t.v[1].y * sy, t.v[1].z * sz);
                        let v2 = Vec3::new(t.v[2].x * sx, t.v[2].y * sy, t.v[2].z * sz);
                        scaled.push(Tri::new(v0, v1, v2, t.sharp));
                    }
                    scaled
                } else {
                    Vec::new()
                }
            }
        };

        let xf = Mat4::from_trs_deg(self.pos, self.rot_deg);
        for t in &mut local {
            let v0 = xf.mul_point(t.v[0]);
            let v1 = xf.mul_point(t.v[1]);
            let v2 = xf.mul_point(t.v[2]);
            t.v = [v0, v1, v2];
            t.n = v1.sub(v0).cross(v2.sub(v0)).normalize();
        }
        local
    }
}

fn wrap_angle_deg(mut a: f32) -> f32 {
    while a > 180.0 {
        a -= 360.0;
    }
    while a <= -180.0 {
        a += 360.0;
    }
    a
}

// ============================================================================
// Watertight Manifold Solid Generators (strictly outward CCW winding)
// ============================================================================

/// Box centered at origin: `[-w/2..w/2] x [-h/2..h/2] x [-d/2..d/2]`. 12 triangles.
pub fn gen_box(w: f32, h: f32, d: f32) -> Vec<Tri> {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let hz = d * 0.5;
    let mut out = Vec::with_capacity(12);
    // Helper pushes a quad (a,b,c,d) in outward CCW order with outer edges marked sharp
    let mut quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| {
        out.push(Tri::new(a, b, c, EDGE_01 | EDGE_12));
        out.push(Tri::new(a, c, d, EDGE_12 | EDGE_20));
    };
    let p000 = Vec3::new(-hx, -hy, -hz);
    let p100 = Vec3::new(hx, -hy, -hz);
    let p110 = Vec3::new(hx, hy, -hz);
    let p010 = Vec3::new(-hx, hy, -hz);
    let p001 = Vec3::new(-hx, -hy, hz);
    let p101 = Vec3::new(hx, -hy, hz);
    let p111 = Vec3::new(hx, hy, hz);
    let p011 = Vec3::new(-hx, hy, hz);

    quad(p001, p101, p111, p011); // +Z front
    quad(p100, p000, p010, p110); // -Z back
    quad(p101, p100, p110, p111); // +X right
    quad(p000, p001, p011, p010); // -X left
    quad(p011, p111, p110, p010); // +Y top
    quad(p000, p100, p101, p001); // -Y bottom
    out
}

/// Watertight cylinder centered at origin along Y axis (`4 * segs` triangles).
pub fn gen_cylinder(r: f32, h: f32, segs: usize) -> Vec<Tri> {
    gen_prism_inner(r, h, segs, false)
}

/// Watertight regular prism (e.g. HexPrism with 6 sides) with sharp vertical creases (`4 * segs` tris).
pub fn gen_prism(r: f32, h: f32, sides: usize) -> Vec<Tri> {
    gen_prism_inner(r, h, sides, true)
}

fn gen_prism_inner(r: f32, h: f32, segs: usize, sharp_verticals: bool) -> Vec<Tri> {
    let n = segs.max(3);
    let hy = h * 0.5;
    let mut out = Vec::with_capacity(n * 4);
    let top_c = Vec3::new(0.0, hy, 0.0);
    let bot_c = Vec3::new(0.0, -hy, 0.0);

    let ring_pt = |i: usize, y: f32| -> Vec3 {
        let ang = (i as f32) * TAU / (n as f32);
        let (s, c) = sin_cos_f32(ang);
        Vec3::new(r * c, y, -r * s)
    };

    for i in 0..n {
        let j = (i + 1) % n;
        let b0 = ring_pt(i, -hy);
        let b1 = ring_pt(j, -hy);
        let t0 = ring_pt(i, hy);
        let t1 = ring_pt(j, hy);

        // Side quad outward CCW: (b0, b1, t1, t0)
        // Check: angle increases CCW around +Y (x=r*cos, z=-r*sin), so b0->b1 is tangent, b0->t0 is +Y.
        // (b1 - b0) x (t1 - b0) = tangent x (+Y) = outward radial!
        let s1 = EDGE_01 | if sharp_verticals { EDGE_12 } else { 0 };
        let s2 = EDGE_12 | if sharp_verticals { EDGE_20 } else { 0 };
        out.push(Tri::new(b0, b1, t1, s1));
        out.push(Tri::new(b0, t1, t0, s2));

        // Top cap (+Y): (top_c, t0, t1) -> (t0 - c) x (t1 - c) = +Y!
        out.push(Tri::new(top_c, t0, t1, EDGE_12));
        // Bottom cap (-Y): (bot_c, b1, b0) -> (b1 - c) x (b0 - c) = -Y!
        out.push(Tri::new(bot_c, b1, b0, EDGE_12));
    }
    out
}

/// Watertight UV sphere centered at origin (`2 * segs * (rings - 1)` triangles).
pub fn gen_sphere(r: f32, rings: usize, segs: usize) -> Vec<Tri> {
    let nr = rings.max(4);
    let ns = segs.max(6);
    let mut out = Vec::with_capacity(ns * (nr - 1) * 2);

    let north = Vec3::new(0.0, r, 0.0);
    let south = Vec3::new(0.0, -r, 0.0);

    let pt = |ring: usize, seg: usize| -> Vec3 {
        let phi = (ring as f32) * PI / (nr as f32); // 0 at north, PI at south
        let (sp, cp) = sin_cos_f32(phi);
        let theta = (seg as f32) * TAU / (ns as f32);
        let (st, ct) = sin_cos_f32(theta);
        Vec3::new(r * sp * ct, r * cp, -r * sp * st)
    };

    // North pole cap (ring 0 -> ring 1): outward CCW is (north, p1_j, p1_i)? Let's verify:
    // At theta=0, p1_i=(+x, y, 0); at theta=d, p1_j=(+x, y, -z).
    // (p1_i - north) = (+x, -dy, 0), (p1_j - north) = (+x, -dy, -z).
    // (p1_i - north) x (p1_j - north) = (+dy*z, +x*z, ... ) -> wait: (+x)(-z) in j-comp is -(-x*z)=+x*z -> +Y!
    // Wait: let's check cross(u, v) = (uy*vz - uz*vy, uz*vx - ux*vz, ux*vy - uy*vx):
    // u = (+x, -dy, 0), v = (+x, -dy, -dz):
    // x: (-dy)(-dz) - 0 = +dy*dz > 0 (outward +X!)
    // y: 0 - (+x)(-dz) = +x*dz > 0 (outward +Y!)
    // So (north, p1_i, p1_j) is OUTWARD CCW!
    for i in 0..ns {
        let j = (i + 1) % ns;
        let a = pt(1, i);
        let b = pt(1, j);
        out.push(Tri::new(north, a, b, 0));
    }

    // Middle latitude bands
    for ri in 1..(nr - 1) {
        let is_equator = ri * 2 == nr;
        for i in 0..ns {
            let j = (i + 1) % ns;
            let t0 = pt(ri, i);
            let t1 = pt(ri, j);
            let b0 = pt(ri + 1, i);
            let b1 = pt(ri + 1, j);
            // Same outward CCW order as cylinder side: (b0, b1, t1, t0)
            let eq = if is_equator { EDGE_12 } else { 0 };
            out.push(Tri::new(b0, b1, t1, 0));
            out.push(Tri::new(b0, t1, t0, eq));
        }
    }

    // South pole cap (ring nr-1 -> south):
    // u = (b0 - south) = (+x, +dy, 0), v = (b1 - south) = (+x, +dy, -dz)
    // u x v -> y = +x*dz (+Y = inward!), so reverse to (south, b1, b0) for outward -Y!
    for i in 0..ns {
        let j = (i + 1) % ns;
        let a = pt(nr - 1, i);
        let b = pt(nr - 1, j);
        out.push(Tri::new(south, b, a, 0));
    }
    out
}

/// Watertight cone or frustum centered at origin along Y (`r1` bottom, `r2` top).
pub fn gen_cone(r1: f32, r2: f32, h: f32, segs: usize) -> Vec<Tri> {
    let n = segs.max(3);
    let hy = h * 0.5;
    let bot_c = Vec3::new(0.0, -hy, 0.0);
    let top_c = Vec3::new(0.0, hy, 0.0);
    let pointed = r2 <= 0.05;
    let mut out = Vec::with_capacity(if pointed { n * 2 } else { n * 4 });

    let ring = |rad: f32, i: usize, y: f32| -> Vec3 {
        let ang = (i as f32) * TAU / (n as f32);
        let (s, c) = sin_cos_f32(ang);
        Vec3::new(rad * c, y, -rad * s)
    };

    for i in 0..n {
        let j = (i + 1) % n;
        let b0 = ring(r1, i, -hy);
        let b1 = ring(r1, j, -hy);
        if pointed {
            out.push(Tri::new(b0, b1, top_c, EDGE_01));
            out.push(Tri::new(bot_c, b1, b0, EDGE_12));
        } else {
            let t0 = ring(r2, i, hy);
            let t1 = ring(r2, j, hy);
            out.push(Tri::new(b0, b1, t1, EDGE_01));
            out.push(Tri::new(b0, t1, t0, EDGE_12));
            out.push(Tri::new(top_c, t0, t1, EDGE_12));
            out.push(Tri::new(bot_c, b1, b0, EDGE_12));
        }
    }
    out
}

/// Watertight torus centered at origin in the XZ plane (`2 * maj_s * min_s` triangles).
pub fn gen_torus(major_r: f32, minor_r: f32, maj_s: usize, min_s: usize) -> Vec<Tri> {
    let nu = maj_s.max(8);
    let nv = min_s.max(6);
    let mut out = Vec::with_capacity(nu * nv * 2);

    let pt = |iu: usize, iv: usize| -> Vec3 {
        let u = (iu as f32) * TAU / (nu as f32); // around Y CCW
        let v = (iv as f32) * TAU / (nv as f32); // around tube cross-section
        let (su, cu) = sin_cos_f32(u);
        let (sv, cv) = sin_cos_f32(v);
        let rad = major_r + minor_r * cv;
        Vec3::new(rad * cu, minor_r * sv, -rad * su)
    };

    // Verify outward winding at u=0, v=0 (outermost +X):
    // du moves in -Z; dv moves in +Y.
    // du x dv = (-Z) x (+Y) = +X (outward!).
    // So quad (p(u,v), p(u+1,v), p(u+1,v+1), p(u,v+1)) is strictly outward CCW!
    for iu in 0..nu {
        let iu1 = (iu + 1) % nu;
        for iv in 0..nv {
            let iv1 = (iv + 1) % nv;
            let p00 = pt(iu, iv);
            let p10 = pt(iu1, iv);
            let p11 = pt(iu1, iv1);
            let p01 = pt(iu, iv1);
            // Subtle highlight edge on top & bottom crests
            let crest = if iv == nv / 4 || iv == (3 * nv) / 4 { EDGE_01 } else { 0 };
            out.push(Tri::new(p00, p10, p11, crest));
            out.push(Tri::new(p00, p11, p01, 0));
        }
    }
    out
}

/// Watertight hollow cylindrical tube (annular ring) centered at origin (`8 * segs` triangles).
pub fn gen_tube(r_outer: f32, r_inner: f32, h: f32, segs: usize) -> Vec<Tri> {
    let n = segs.max(6);
    let ri = r_inner.min(r_outer - 0.5).max(0.5);
    let hy = h * 0.5;
    let mut out = Vec::with_capacity(n * 8);

    let ring = |rad: f32, i: usize, y: f32| -> Vec3 {
        let ang = (i as f32) * TAU / (n as f32);
        let (s, c) = sin_cos_f32(ang);
        Vec3::new(rad * c, y, -rad * s)
    };

    for i in 0..n {
        let j = (i + 1) % n;
        let ob0 = ring(r_outer, i, -hy);
        let ob1 = ring(r_outer, j, -hy);
        let ot0 = ring(r_outer, i, hy);
        let ot1 = ring(r_outer, j, hy);

        let ib0 = ring(ri, i, -hy);
        let ib1 = ring(ri, j, -hy);
        let it0 = ring(ri, i, hy);
        let it1 = ring(ri, j, hy);

        // Outer wall (outward radial): (ob0, ob1, ot1, ot0)
        out.push(Tri::new(ob0, ob1, ot1, EDGE_01));
        out.push(Tri::new(ob0, ot1, ot0, EDGE_12));

        // Inner bore wall (inward radial toward Y axis): reverse of outer -> (ib1, ib0, it0, it1)
        out.push(Tri::new(ib1, ib0, it0, EDGE_01));
        out.push(Tri::new(ib1, it0, it1, EDGE_12));

        // Top annular ring (+Y): (it0, ot0, ot1, it1)
        // Check: (ot0 - it0) = +radial, (ot1 - ot0) = +tangent -> radial x tangent = +Y!
        out.push(Tri::new(it0, ot0, ot1, EDGE_12));
        out.push(Tri::new(it0, ot1, it1, EDGE_12));

        // Bottom annular ring (-Y): reverse -> (ob0, ib0, ib1, ob1)
        out.push(Tri::new(ob0, ib0, ib1, EDGE_12));
        out.push(Tri::new(ob0, ib1, ob1, EDGE_12));
    }
    out
}

// ============================================================================
// Scene / Assembly Model with 16-level Undo/Redo
// ============================================================================

#[derive(Debug, Clone)]
struct SceneSnapshot {
    parts: Vec<SolidPart>,
    selected_idx: Option<usize>,
    next_id: u32,
}

#[derive(Debug, Clone)]
pub struct CadScene {
    pub parts: Vec<SolidPart>,
    pub selected_idx: Option<usize>,
    pub next_id: u32,
    undo_stack: Vec<SceneSnapshot>,
    redo_stack: Vec<SceneSnapshot>,
}

impl CadScene {
    /// Create the preloaded multi-part **Mechanical Flange & Gear Assembly** showcase:
    /// Base Flange Cylinder + Hollow Central Hub + Top Collar Torus + 4 Hex Bolt Bosses.
    pub fn new_flange_showcase() -> Self {
        let mut parts = Vec::with_capacity(7);
        // 1. Base Flange Cylinder (R=40mm, H=10mm, resting on Y=0..10)
        parts.push(SolidPart {
            id: 1,
            name: String::from("Base Flange"),
            kind: PrimitiveKind::Cylinder,
            dim_a: 40.0,
            dim_b: 10.0,
            dim_c: 0.0,
            segments: 28,
            pos: [0.0, 5.0, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            material_idx: 0, // Machined Steel
            visible: true,
            imported_tris: None,
        });
        // 2. Central Hub Tube (Outer R=20mm, H=26mm, Inner bore R=10mm, Y=10..36)
        parts.push(SolidPart {
            id: 2,
            name: String::from("Central Hub"),
            kind: PrimitiveKind::Tube,
            dim_a: 20.0,
            dim_b: 26.0,
            dim_c: 10.0,
            segments: 24,
            pos: [0.0, 23.0, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            material_idx: 1, // Anodized Cobalt
            visible: true,
            imported_tris: None,
        });
        // 3. Top Collar Torus (Major R=15mm, Minor r=3.2mm, seated at Y=37.5)
        parts.push(SolidPart {
            id: 3,
            name: String::from("Top Collar"),
            kind: PrimitiveKind::Torus,
            dim_a: 15.0,
            dim_b: 3.2,
            dim_c: 0.0,
            segments: 24,
            pos: [0.0, 37.5, 0.0],
            rot_deg: [0.0, 0.0, 0.0],
            material_idx: 3, // Machined Brass
            visible: true,
            imported_tris: None,
        });
        // 4..7. Four Polar Hex Bolt Bosses at R=29mm (90 deg apart)
        let boss_coords = [
            ("Bolt Boss +X", [29.0, 12.0, 0.0]),
            ("Bolt Boss +Z", [0.0, 12.0, 29.0]),
            ("Bolt Boss -X", [-29.0, 12.0, 0.0]),
            ("Bolt Boss -Z", [0.0, 12.0, -29.0]),
        ];
        for (idx, &(nm, pos)) in boss_coords.iter().enumerate() {
            parts.push(SolidPart {
                id: 4 + idx as u32,
                name: String::from(nm),
                kind: PrimitiveKind::HexPrism,
                dim_a: 6.5,
                dim_b: 14.0,
                dim_c: 0.0,
                segments: 6,
                pos,
                rot_deg: [0.0, 0.0, 0.0],
                material_idx: 4, // Copper Alloy
                visible: true,
                imported_tris: None,
            });
        }

        Self {
            parts,
            selected_idx: Some(1), // Central Hub highlighted by default
            next_id: 8,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn new_blank() -> Self {
        let p = SolidPart::default_primitive(1, PrimitiveKind::Box, 1);
        Self {
            parts: alloc::vec![p],
            selected_idx: Some(0),
            next_id: 2,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn undo_len(&self) -> usize {
        self.undo_stack.len()
    }

    pub fn redo_len(&self) -> usize {
        self.redo_stack.len()
    }

    fn snapshot(&self) -> SceneSnapshot {
        SceneSnapshot {
            parts: self.parts.clone(),
            selected_idx: self.selected_idx,
            next_id: self.next_id,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        if self.redo_stack.len() >= MAX_UNDO {
            self.redo_stack.remove(0);
        }
        self.redo_stack.push(self.snapshot());
        self.parts = prev.parts;
        self.selected_idx = prev.selected_idx;
        self.next_id = prev.next_id;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        if self.undo_stack.len() >= MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.snapshot());
        self.parts = next.parts;
        self.selected_idx = next.selected_idx;
        self.next_id = next.next_id;
        true
    }

    pub fn selected(&self) -> Option<&SolidPart> {
        self.selected_idx.and_then(|i| self.parts.get(i))
    }

    pub fn add_primitive(&mut self, kind: PrimitiveKind) -> Option<usize> {
        if self.parts.len() >= MAX_PARTS {
            return None;
        }
        self.push_undo();
        let id = self.next_id;
        self.next_id += 1;
        let mat_idx = (id as usize) % MATERIALS.len();
        let mut part = SolidPart::default_primitive(id, kind, mat_idx);
        // Offset new primitives cleanly clear of a 24x24 default part at origin (zero Z-fighting)
        if !self.parts.is_empty() {
            let offset_slot = (self.parts.len() % 6) as f32;
            let ang = offset_slot * (TAU / 6.0);
            let (s, c) = sin_cos_f32(ang);
            part.pos[0] = (c * 36.0) as i32 as f32;
            part.pos[2] = (s * 36.0) as i32 as f32;
        }
        self.parts.push(part);
        let idx = self.parts.len() - 1;
        self.selected_idx = Some(idx);
        Some(idx)
    }

    pub fn add_imported_mesh(&mut self, name: String, tris: Vec<Tri>) -> Option<usize> {
        if self.parts.len() >= MAX_PARTS || tris.is_empty() {
            return None;
        }
        self.push_undo();
        let id = self.next_id;
        self.next_id += 1;
        let part = SolidPart::from_imported(id, name, tris, (id as usize) % MATERIALS.len());
        self.parts.push(part);
        let idx = self.parts.len() - 1;
        self.selected_idx = Some(idx);
        Some(idx)
    }

    pub fn duplicate_selected(&mut self) -> Option<usize> {
        if self.parts.len() >= MAX_PARTS {
            return None;
        }
        let src = self.selected()?.clone();
        self.push_undo();
        let id = self.next_id;
        self.next_id += 1;
        let mut dup = src;
        dup.id = id;
        dup.name = format!("{} Copy", dup.name);
        dup.pos[0] = clamp_f32(dup.pos[0] + 16.0, -150.0, 150.0);
        self.parts.push(dup);
        let idx = self.parts.len() - 1;
        self.selected_idx = Some(idx);
        Some(idx)
    }

    /// Mirror the selected part across the YZ plane (X -> -X).
    pub fn mirror_selected_x(&mut self) -> Option<usize> {
        if self.parts.len() >= MAX_PARTS {
            return None;
        }
        let src = self.selected()?.clone();
        self.push_undo();
        let id = self.next_id;
        self.next_id += 1;
        let mut mir = src;
        mir.id = id;
        mir.name = format!("{} MirX", mir.name);
        if abs_f32(mir.pos[0]) < 1.0 {
            mir.pos[0] = -24.0;
        } else {
            mir.pos[0] = -mir.pos[0];
        }
        mir.rot_deg[1] = wrap_angle_deg(-mir.rot_deg[1]);
        mir.rot_deg[2] = wrap_angle_deg(-mir.rot_deg[2]);
        if let Some(ref mut tris) = mir.imported_tris {
            for t in tris.iter_mut() {
                let v0 = Vec3::new(-t.v[0].x, t.v[0].y, t.v[0].z);
                let v1 = Vec3::new(-t.v[2].x, t.v[2].y, t.v[2].z);
                let v2 = Vec3::new(-t.v[1].x, t.v[1].y, t.v[1].z);
                *t = Tri::new(v0, v1, v2, t.sharp);
            }
        }
        self.parts.push(mir);
        let idx = self.parts.len() - 1;
        self.selected_idx = Some(idx);
        Some(idx)
    }

    /// Create a 4x circular Polar Array around the Y axis (adds 3 rotated copies at 90/180/270 deg).
    pub fn polar_array_selected(&mut self, count: usize) -> usize {
        let count = count.clamp(2, 8);
        let Some(src) = self.selected().cloned() else {
            return 0;
        };
        let avail = MAX_PARTS.saturating_sub(self.parts.len());
        let to_add = (count - 1).min(avail);
        if to_add == 0 {
            return 0;
        }
        self.push_undo();
        let (base_x, base_z) = if abs_f32(src.pos[0]) < 1.0 && abs_f32(src.pos[2]) < 1.0 {
            (26.0, 0.0)
        } else {
            (src.pos[0], src.pos[2])
        };
        for k in 1..=to_add {
            let ang = (k as f32) * TAU / (count as f32);
            let (s, c) = sin_cos_f32(ang);
            let id = self.next_id;
            self.next_id += 1;
            let mut copy = src.clone();
            copy.id = id;
            copy.name = format!("{} #{}", src.name, k + 1);
            copy.pos[0] = clamp_f32(base_x * c + base_z * s, -150.0, 150.0);
            copy.pos[2] = clamp_f32(-base_x * s + base_z * c, -150.0, 150.0);
            copy.rot_deg[1] = wrap_angle_deg(src.rot_deg[1] + (k as f32) * (360.0 / count as f32));
            self.parts.push(copy);
        }
        to_add
    }

    pub fn delete_selected(&mut self) -> bool {
        let Some(idx) = self.selected_idx else {
            return false;
        };
        if idx >= self.parts.len() {
            return false;
        }
        self.push_undo();
        self.parts.remove(idx);
        if self.parts.is_empty() {
            self.selected_idx = None;
        } else {
            self.selected_idx = Some(idx.min(self.parts.len() - 1));
        }
        true
    }

    pub fn toggle_visibility(&mut self, idx: usize) -> Option<bool> {
        if idx >= self.parts.len() {
            return None;
        }
        self.push_undo();
        self.parts[idx].visible = !self.parts[idx].visible;
        Some(self.parts[idx].visible)
    }

    pub fn set_selected_material(&mut self, mat_idx: usize) -> bool {
        let Some(idx) = self.selected_idx else {
            return false;
        };
        if idx >= self.parts.len() {
            return false;
        }
        self.push_undo();
        self.parts[idx].material_idx = mat_idx % MATERIALS.len();
        true
    }

    pub fn step_selected_param(&mut self, field: ParamField, dir: i32) -> bool {
        let Some(idx) = self.selected_idx else {
            return false;
        };
        if idx >= self.parts.len() {
            return false;
        }
        self.push_undo();
        self.parts[idx].step_param(field, dir);
        true
    }

    pub fn set_selected_param(&mut self, field: ParamField, value: f32) -> bool {
        let Some(idx) = self.selected_idx else {
            return false;
        };
        if idx >= self.parts.len() {
            return false;
        }
        self.push_undo();
        self.parts[idx].set_param(field, value);
        true
    }

    /// Evaluate all visible parts into world-space meshes and exact mass properties.
    pub fn evaluate(&self) -> (Vec<PartMesh>, MassProperties) {
        let mut meshes = Vec::with_capacity(self.parts.len());
        let mut props = MassProperties {
            visible_parts: 0,
            total_parts: self.parts.len(),
            triangle_count: 0,
            volume_mm3: 0.0,
            surface_area_mm2: 0.0,
            bbox: Aabb::EMPTY,
        };

        for (i, part) in self.parts.iter().enumerate() {
            if !part.visible {
                continue;
            }
            let tris = part.build_world_tris();
            let (vol, area, bb) = compute_mesh_mass(&tris);
            props.visible_parts += 1;
            props.triangle_count += tris.len();
            props.volume_mm3 += vol;
            props.surface_area_mm2 += area;
            if bb.valid {
                props.bbox.expand(bb.min);
                props.bbox.expand(bb.max);
            }
            let mat = part.material();
            meshes.push(PartMesh {
                part_id: part.id,
                name: part.name.clone(),
                color: mat.rgb,
                specular: mat.specular,
                selected: self.selected_idx == Some(i),
                tris,
            });
        }

        (meshes, props)
    }
}

/// Compute exact `(volume_mm3, surface_area_mm2, aabb)` for a closed triangle mesh using
/// the divergence theorem: `V = |sum(v0 . (v1 x v2)) / 6|`.
pub fn compute_mesh_mass(tris: &[Tri]) -> (f32, f32, Aabb) {
    let mut signed_vol6 = 0.0f32;
    let mut area2 = 0.0f32;
    let mut bbox = Aabb::EMPTY;

    for t in tris {
        let v0 = t.v[0];
        let v1 = t.v[1];
        let v2 = t.v[2];
        bbox.expand(v0);
        bbox.expand(v1);
        bbox.expand(v2);

        signed_vol6 += v0.dot(v1.cross(v2));
        area2 += v1.sub(v0).cross(v2.sub(v0)).len();
    }

    (abs_f32(signed_vol6) / 6.0, area2 * 0.5, bbox)
}
