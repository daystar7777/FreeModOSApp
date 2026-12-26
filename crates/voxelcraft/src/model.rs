//! VoxelCraft — Core pure-integer voxel grid, curated 16-color palette, tools, camera, and presets.
#![deny(clippy::float_arithmetic)]

use alloc::{format, string::String, vec, vec::Vec};

pub const GRID_DIM: usize = 16;
pub const GRID_LEN: usize = GRID_DIM * GRID_DIM * GRID_DIM; // 4096
pub const PALETTE_LEN: usize = 16;

/// 1-based palette index for emissive glow (Watchtower lantern/window & accents).
pub const EMISSIVE_GOLD_IDX: u8 = 14;
pub const EMISSIVE_CYAN_IDX: u8 = 12;
pub const EMISSIVE_VIOLET_IDX: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Swatch {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub name: &'static str,
}

impl Swatch {
    pub const fn new(r: u8, g: u8, b: u8, name: &'static str) -> Self {
        Self { r, g, b, name }
    }

    pub fn hex_string(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }
}

/// Curated 16-color architectural & fantasy palette (1-based indices `1..=16`).
pub const DEFAULT_PALETTE: [Swatch; PALETTE_LEN] = [
    Swatch::new(0x3D, 0x45, 0x52, "Slate Stone"),   // 1
    Swatch::new(0x6B, 0x75, 0x87, "Castle Stone"),  // 2
    Swatch::new(0x9B, 0xA6, 0xB8, "Light Stone"),   // 3
    Swatch::new(0xE2, 0xE8, 0xF0, "Foam Marble"),   // 4
    Swatch::new(0x5C, 0x3D, 0x2E, "Dark Oak"),      // 5
    Swatch::new(0x8B, 0x5A, 0x3C, "Warm Timber"),   // 6
    Swatch::new(0xC4, 0x8A, 0x5A, "Sandstone"),     // 7
    Swatch::new(0x23, 0x5D, 0x43, "Deep Pine"),     // 8
    Swatch::new(0x38, 0x91, 0x64, "Emerald Moss"),  // 9
    Swatch::new(0x6E, 0xCF, 0x93, "Sunlit Leaf"),   // 10
    Swatch::new(0x1D, 0x56, 0xC8, "Deep Water"),    // 11
    Swatch::new(0x38, 0xBD, 0xF8, "Sky Cyan"),      // 12
    Swatch::new(0xE8, 0x92, 0x1A, "Amber Gold"),    // 13
    Swatch::new(0xFD, 0xE0, 0x47, "Glow Gold"),     // 14
    Swatch::new(0xDC, 0x26, 0x26, "Crimson Flag"),  // 15
    Swatch::new(0x8B, 0x5C, 0xF6, "Arcane Violet"), // 16
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Attach,
    Erase,
    Paint,
    BoxFill,
    LayerFill,
    Eyedropper,
}

impl Tool {
    pub const ALL: [Tool; 6] = [
        Tool::Attach,
        Tool::Erase,
        Tool::Paint,
        Tool::BoxFill,
        Tool::LayerFill,
        Tool::Eyedropper,
    ];

    pub fn from_index(i: usize) -> Self {
        Self::ALL.get(i).copied().unwrap_or(Tool::Attach)
    }

    pub const fn name(self) -> &'static str {
        match self {
            Tool::Attach => "Attach",
            Tool::Erase => "Erase",
            Tool::Paint => "Paint",
            Tool::BoxFill => "Box Fill",
            Tool::LayerFill => "Layer Fill",
            Tool::Eyedropper => "Eyedropper",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Tool::Attach => "Attach",
            Tool::Erase => "Erase",
            Tool::Paint => "Paint",
            Tool::BoxFill => "Box",
            Tool::LayerFill => "Layer",
            Tool::Eyedropper => "Pick",
        }
    }

    pub const fn shortcut(self) -> &'static str {
        match self {
            Tool::Attach => "A",
            Tool::Erase => "X",
            Tool::Paint => "P",
            Tool::BoxFill => "B",
            Tool::LayerFill => "L",
            Tool::Eyedropper => "I",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pitch {
    Low,
    Iso,
    TopDown,
}

impl Pitch {
    pub const fn label(self) -> &'static str {
        match self {
            Pitch::Low => "Low",
            Pitch::Iso => "Iso",
            Pitch::TopDown => "Top",
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Pitch::Low => 0,
            Pitch::Iso => 1,
            Pitch::TopDown => 2,
        }
    }

    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Pitch::Low,
            2 => Pitch::TopDown,
            _ => Pitch::Iso,
        }
    }

    pub const fn up(self) -> Self {
        match self {
            Pitch::Low => Pitch::Iso,
            Pitch::Iso => Pitch::TopDown,
            Pitch::TopDown => Pitch::TopDown,
        }
    }

    pub const fn down(self) -> Self {
        match self {
            Pitch::Low => Pitch::Low,
            Pitch::Iso => Pitch::Low,
            Pitch::TopDown => Pitch::Iso,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    X1,
    X2,
}

impl Zoom {
    pub const fn label(self) -> &'static str {
        match self {
            Zoom::X1 => "1x",
            Zoom::X2 => "2x",
        }
    }

    /// Screen pixels per voxel unit in Q0.
    pub const fn px_scale(self) -> i32 {
        match self {
            Zoom::X1 => 16,
            Zoom::X2 => 26,
        }
    }

    pub const fn as_u8(self) -> u8 {
        match self {
            Zoom::X1 => 1,
            Zoom::X2 => 2,
        }
    }

    pub const fn from_u8(v: u8) -> Self {
        if v >= 2 {
            Zoom::X2
        } else {
            Zoom::X1
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    CastleTower,
    CyberMech,
    FloatingTree,
    BlankGrid,
}

impl Preset {
    pub const ALL: [Preset; 4] = [
        Preset::CastleTower,
        Preset::CyberMech,
        Preset::FloatingTree,
        Preset::BlankGrid,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Preset::CastleTower => "Castle Tower",
            Preset::CyberMech => "Cyber Mech",
            Preset::FloatingTree => "Floating Tree",
            Preset::BlankGrid => "Blank Grid",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Preset::CastleTower => "Castle Tower",
            Preset::CyberMech => "Cyber Mech",
            Preset::FloatingTree => "Float Tree",
            Preset::BlankGrid => "Blank Grid",
        }
    }
}

/// Six cardinal voxel faces (matches picking buffer encoding and Wavefront OBJ normals).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Face {
    PosX = 0,
    NegX = 1,
    PosY = 2,
    NegY = 3,
    PosZ = 4,
    NegZ = 5,
}

impl Face {
    pub const ALL: [Face; 6] = [
        Face::PosX,
        Face::NegX,
        Face::PosY,
        Face::NegY,
        Face::PosZ,
        Face::NegZ,
    ];

    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Face::PosX),
            1 => Some(Face::NegX),
            2 => Some(Face::PosY),
            3 => Some(Face::NegY),
            4 => Some(Face::PosZ),
            5 => Some(Face::NegZ),
            _ => None,
        }
    }

    pub const fn normal(self) -> (i32, i32, i32) {
        match self {
            Face::PosX => (1, 0, 0),
            Face::NegX => (-1, 0, 0),
            Face::PosY => (0, 1, 0),
            Face::NegY => (0, -1, 0),
            Face::PosZ => (0, 0, 1),
            Face::NegZ => (0, 0, -1),
        }
    }

    /// 1-based normal index in exported Wavefront `.obj`.
    pub const fn obj_normal_idx(self) -> usize {
        (self as usize) + 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusField {
    None,
    FilePath,
}

/// Heap-backed `16×16×16` voxel volume (`0` = empty, `1..=16` = 1-based palette color).
/// Guaranteed minimal stack footprint (24 bytes on stack) for 64 KiB bare-metal safety.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoxelGrid {
    pub cells: Vec<u8>,
}

impl VoxelGrid {
    pub fn new_empty() -> Self {
        Self {
            cells: vec![0u8; GRID_LEN],
        }
    }

    #[inline]
    pub const fn idx(x: usize, y: usize, z: usize) -> usize {
        y * (GRID_DIM * GRID_DIM) + z * GRID_DIM + x
    }

    #[inline]
    pub fn in_bounds(x: i32, y: i32, z: i32) -> bool {
        (0..GRID_DIM as i32).contains(&x)
            && (0..GRID_DIM as i32).contains(&y)
            && (0..GRID_DIM as i32).contains(&z)
    }

    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        if Self::in_bounds(x, y, z) {
            self.cells[Self::idx(x as usize, y as usize, z as usize)]
        } else {
            0
        }
    }

    #[inline]
    pub fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.get(x, y, z) != 0
    }

    #[inline]
    pub fn set(&mut self, x: i32, y: i32, z: i32, color: u8) -> bool {
        if !Self::in_bounds(x, y, z) {
            return false;
        }
        let clamped = if color > PALETTE_LEN as u8 {
            ((color - 1) % PALETTE_LEN as u8) + 1
        } else {
            color
        };
        let i = Self::idx(x as usize, y as usize, z as usize);
        if self.cells[i] != clamped {
            self.cells[i] = clamped;
            true
        } else {
            false
        }
    }

    pub fn fill_box(
        &mut self,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        color: u8,
    ) {
        let min_x = x0.min(x1).max(0);
        let max_x = x0.max(x1).min(GRID_DIM as i32 - 1);
        let min_y = y0.min(y1).max(0);
        let max_y = y0.max(y1).min(GRID_DIM as i32 - 1);
        let min_z = z0.min(z1).max(0);
        let max_z = z0.max(z1).min(GRID_DIM as i32 - 1);
        for y in min_y..=max_y {
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    self.set(x, y, z, color);
                }
            }
        }
    }

    pub fn clear(&mut self) {
        for c in &mut self.cells {
            *c = 0;
        }
    }

    pub fn voxel_count(&self) -> usize {
        self.cells.iter().filter(|&&c| c != 0).count()
    }

    /// Count exposed faces (faces adjacent to empty space or grid boundary).
    pub fn exposed_face_count(&self) -> usize {
        let mut count = 0usize;
        for y in 0..GRID_DIM as i32 {
            for z in 0..GRID_DIM as i32 {
                for x in 0..GRID_DIM as i32 {
                    if self.get(x, y, z) == 0 {
                        continue;
                    }
                    for face in Face::ALL {
                        let (nx, ny, nz) = face.normal();
                        if !self.is_solid(x + nx, y + ny, z + nz) {
                            count += 1;
                        }
                    }
                }
            }
        }
        count
    }

    /// Rotate the entire 3D volume 90 degrees clockwise around the vertical Y axis.
    pub fn rotate_y_90(&mut self) {
        let mut next = vec![0u8; GRID_LEN];
        for y in 0..GRID_DIM {
            for z in 0..GRID_DIM {
                for x in 0..GRID_DIM {
                    let c = self.cells[Self::idx(x, y, z)];
                    if c != 0 {
                        let nx = GRID_DIM - 1 - z;
                        let nz = x;
                        next[Self::idx(nx, y, nz)] = c;
                    }
                }
            }
        }
        self.cells = next;
    }

    /// Flip the entire volume across the X axis (`x -> 15 - x`).
    pub fn flip_x(&mut self) {
        for y in 0..GRID_DIM {
            for z in 0..GRID_DIM {
                for x in 0..(GRID_DIM / 2) {
                    let a = Self::idx(x, y, z);
                    let b = Self::idx(GRID_DIM - 1 - x, y, z);
                    self.cells.swap(a, b);
                }
            }
        }
    }

    /// Flip the entire volume across the Z axis (`z -> 15 - z`).
    pub fn flip_z(&mut self) {
        for y in 0..GRID_DIM {
            for z in 0..(GRID_DIM / 2) {
                for x in 0..GRID_DIM {
                    let a = Self::idx(x, y, z);
                    let b = Self::idx(x, y, GRID_DIM - 1 - z);
                    self.cells.swap(a, b);
                }
            }
        }
    }
}
