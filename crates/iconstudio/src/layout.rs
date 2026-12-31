//! Pure-integer window geometry (`900x600` at `(60, 44)`) and deterministic UI hit-testing
//! for IconStudio Pro. Shared between `ui.rs`, `semantic.rs`, and host unit tests.

use gui_core::Rect;

use crate::model::{CANVAS_SIZE, PALETTE_COUNT};

pub const WIN_X: i32 = 60;
pub const WIN_Y: i32 = 44;
pub const WIN_W: i32 = 900;
pub const WIN_H: i32 = 600;

pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, 28);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(6, 30, 888, 34);
pub const LEFT_RAIL_RECT: Rect = Rect::from_xywh(6, 68, 176, 500);
pub const BRUSH_SLIDER_RECT: Rect = Rect::from_xywh(12, 70, 160, 16);
pub const PALETTE_LIST_RECT: Rect = Rect::from_xywh(12, 214, 160, 96);
pub const EMBLEM_LIST_RECT: Rect = Rect::from_xywh(12, 328, 160, 130);
pub const CENTER_PANEL_RECT: Rect = Rect::from_xywh(188, 68, 404, 500);
pub const RIGHT_PANEL_RECT: Rect = Rect::from_xywh(598, 68, 296, 500);
pub const STATUS_RECT: Rect = Rect::from_xywh(6, 572, 888, 24);

/// 64x64 master pixel canvas scaled cleanly at exact 6x integer zoom (384x384 px).
pub const CANVAS_ZOOM: i32 = 6;
pub const CANVAS_RECT: Rect = Rect::from_xywh(198, 94, 384, 384);

/// Right-panel simultaneous 7-size live preview strip container.
pub const PREVIEW_STRIP_RECT: Rect = Rect::from_xywh(604, 86, 284, 246);
pub const PREVIEW_128_RECT: Rect = Rect::from_xywh(612, 184, 128, 128);
pub const PREVIEW_256_RECT: Rect = Rect::from_xywh(752, 184, 128, 128);

/// Small/medium 1:1 native preview positions `(size, x, y)` along Row 1 of the preview strip.
pub const SMALL_PREVIEW_SLOTS: [(u32, i32, i32); 5] = [
    (16, 620, 142),
    (24, 652, 134),
    (32, 692, 126),
    (48, 740, 110),
    (64, 804, 94),
];

// ============================================================================
// Top Toolbar Controls (`y = 35, h = 24`)
// ============================================================================

pub const fn new_btn_rect() -> Rect { Rect::from_xywh(10, 35, 40, 24) }
pub const fn demo_btn_rect() -> Rect { Rect::from_xywh(54, 35, 46, 24) }
pub const fn save_btn_rect() -> Rect { Rect::from_xywh(104, 35, 44, 24) }
pub const fn load_btn_rect() -> Rect { Rect::from_xywh(152, 35, 44, 24) }

pub const fn export_ico_rect() -> Rect { Rect::from_xywh(204, 35, 46, 24) }
pub const fn export_icns_rect() -> Rect { Rect::from_xywh(254, 35, 50, 24) }
pub const fn export_svg_rect() -> Rect { Rect::from_xywh(308, 35, 46, 24) }
pub const fn export_png256_rect() -> Rect { Rect::from_xywh(358, 35, 58, 24) }
pub const fn export_pack_rect() -> Rect { Rect::from_xywh(420, 35, 46, 24) }

pub const fn undo_rect() -> Rect { Rect::from_xywh(474, 35, 46, 24) }
pub const fn redo_rect() -> Rect { Rect::from_xywh(524, 35, 46, 24) }
pub const fn clear_rect() -> Rect { Rect::from_xywh(574, 35, 46, 24) }

pub const fn grid_rect() -> Rect { Rect::from_xywh(628, 35, 44, 24) }
pub const fn sym_x_rect() -> Rect { Rect::from_xywh(676, 35, 48, 24) }
pub const fn sym_y_rect() -> Rect { Rect::from_xywh(728, 35, 48, 24) }
pub const fn fill_rect() -> Rect { Rect::from_xywh(780, 35, 42, 24) }
pub const fn badge_rect() -> Rect { Rect::from_xywh(826, 35, 62, 24) }

// ============================================================================
// Left Rail Controls (Tools, Brush Size, 16-Color Palette, 10 Emblems, Ops)
// ============================================================================

pub const fn tool_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(12 + col * 82, 88 + row * 28, 78, 24)
}

pub const fn brush_size_rect(idx: usize) -> Rect {
    Rect::from_xywh(12 + (idx as i32) * 54, 174, 50, 22)
}

pub const fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(12 + col * 41, 216 + row * 24, 37, 20)
}

pub const fn emblem_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(12 + col * 82, 330 + row * 26, 78, 22)
}

pub const fn flip_h_rect() -> Rect { Rect::from_xywh(12, 480, 78, 24) }
pub const fn flip_v_rect() -> Rect { Rect::from_xywh(94, 480, 78, 24) }
pub const fn rot90_rect() -> Rect { Rect::from_xywh(12, 508, 78, 24) }
pub const fn swap_bg_rect() -> Rect { Rect::from_xywh(94, 508, 78, 24) }

// ============================================================================
// Center Panel Path Input
// ============================================================================

pub const fn path_input_rect() -> Rect { Rect::from_xywh(198, 506, 384, 26) }

// ============================================================================
// Right Panel: Platform Masks, Background Presets, Effects & Backdrop Colors
// ============================================================================

pub const fn mask_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(606, 354, 90, 24),
        1 => Rect::from_xywh(700, 354, 90, 24),
        2 => Rect::from_xywh(794, 354, 92, 24),
        3 => Rect::from_xywh(606, 382, 138, 24),
        _ => Rect::from_xywh(748, 382, 138, 24),
    }
}

pub const fn bg_preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(606 + col * 142, 428 + row * 28, 138, 24)
}

pub const fn border_toggle_rect() -> Rect { Rect::from_xywh(606, 504, 88, 24) }
pub const fn shadow_toggle_rect() -> Rect { Rect::from_xywh(698, 504, 88, 24) }
pub const fn theme_cycle_rect() -> Rect { Rect::from_xywh(790, 504, 96, 24) }

pub const fn set_bg_primary_rect() -> Rect { Rect::from_xywh(606, 532, 138, 24) }
pub const fn set_bg_secondary_rect() -> Rect { Rect::from_xywh(748, 532, 138, 24) }

// ============================================================================
// Hit Target Enumeration & Coordinate Mapping
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    NewIcon,
    DemoReset,
    SaveProj,
    LoadProj,
    ExportIco,
    ExportIcns,
    ExportSvg,
    ExportPng256,
    ExportPngPack,
    Undo,
    Redo,
    ClearCanvas,
    GridToggle,
    SymXToggle,
    SymYToggle,
    FillToggle,
    BadgeToggle,
    Tool(usize),
    BrushSize(usize),
    Swatch(usize),
    Emblem(usize),
    FlipH,
    FlipV,
    Rot90,
    SwapBg,
    Canvas,
    PathInput,
    Mask(usize),
    BgPreset(usize),
    BorderToggle,
    ShadowToggle,
    ThemeCycle,
    SetBgPrimary,
    SetBgSecondary,
}

/// Convert window pixel coordinates into `(0..64, 0..64)` master icon pixel coordinates.
pub fn canvas_pixel_at(x: i32, y: i32) -> Option<(i32, i32)> {
    if !CANVAS_RECT.contains_point(x, y) {
        return None;
    }
    let px = (x - CANVAS_RECT.left) / CANVAS_ZOOM;
    let py = (y - CANVAS_RECT.top) / CANVAS_ZOOM;
    if (0..CANVAS_SIZE as i32).contains(&px) && (0..CANVAS_SIZE as i32).contains(&py) {
        Some((px, py))
    } else {
        None
    }
}

/// Hit-test a pointer position against all interactive UI controls.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }
    if path_input_rect().contains_point(x, y) {
        return Some(UiTarget::PathInput);
    }

    // Top toolbar
    let toolbar_items = [
        (new_btn_rect(), UiTarget::NewIcon),
        (demo_btn_rect(), UiTarget::DemoReset),
        (save_btn_rect(), UiTarget::SaveProj),
        (load_btn_rect(), UiTarget::LoadProj),
        (export_ico_rect(), UiTarget::ExportIco),
        (export_icns_rect(), UiTarget::ExportIcns),
        (export_svg_rect(), UiTarget::ExportSvg),
        (export_png256_rect(), UiTarget::ExportPng256),
        (export_pack_rect(), UiTarget::ExportPngPack),
        (undo_rect(), UiTarget::Undo),
        (redo_rect(), UiTarget::Redo),
        (clear_rect(), UiTarget::ClearCanvas),
        (grid_rect(), UiTarget::GridToggle),
        (sym_x_rect(), UiTarget::SymXToggle),
        (sym_y_rect(), UiTarget::SymYToggle),
        (fill_rect(), UiTarget::FillToggle),
        (badge_rect(), UiTarget::BadgeToggle),
    ];
    for (r, target) in toolbar_items {
        if r.contains_point(x, y) {
            return Some(target);
        }
    }

    // Left rail
    for i in 0..6 {
        if tool_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tool(i));
        }
    }
    for i in 0..3 {
        if brush_size_rect(i).contains_point(x, y) {
            return Some(UiTarget::BrushSize(i));
        }
    }
    for i in 0..PALETTE_COUNT {
        if swatch_rect(i).contains_point(x, y) {
            return Some(UiTarget::Swatch(i));
        }
    }
    for i in 0..10 {
        if emblem_rect(i).contains_point(x, y) {
            return Some(UiTarget::Emblem(i));
        }
    }
    if flip_h_rect().contains_point(x, y) {
        return Some(UiTarget::FlipH);
    }
    if flip_v_rect().contains_point(x, y) {
        return Some(UiTarget::FlipV);
    }
    if rot90_rect().contains_point(x, y) {
        return Some(UiTarget::Rot90);
    }
    if swap_bg_rect().contains_point(x, y) {
        return Some(UiTarget::SwapBg);
    }

    // Right inspector
    for i in 0..5 {
        if mask_rect(i).contains_point(x, y) {
            return Some(UiTarget::Mask(i));
        }
    }
    for i in 0..4 {
        if bg_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::BgPreset(i));
        }
    }
    if border_toggle_rect().contains_point(x, y) {
        return Some(UiTarget::BorderToggle);
    }
    if shadow_toggle_rect().contains_point(x, y) {
        return Some(UiTarget::ShadowToggle);
    }
    if theme_cycle_rect().contains_point(x, y) {
        return Some(UiTarget::ThemeCycle);
    }
    if set_bg_primary_rect().contains_point(x, y) {
        return Some(UiTarget::SetBgPrimary);
    }
    if set_bg_secondary_rect().contains_point(x, y) {
        return Some(UiTarget::SetBgSecondary);
    }

    None
}
