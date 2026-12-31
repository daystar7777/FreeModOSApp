//! ColorGrade deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared by `ui.rs` (rendering & pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{CURVE_POINTS, PRESET_COUNT, PRIMARY_COUNT, ScopeMode, WheelId};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 34);

pub const LEFT_PANEL_RECT: Rect = Rect::from_xywh(0, 66, 190, 286);
pub const VIEWPORT_PANEL_RECT: Rect = Rect::from_xywh(190, 66, 436, 286);
pub const SCOPES_PANEL_RECT: Rect = Rect::from_xywh(626, 66, WIN_W - 626, 286);

pub const IMAGE_FRAME_RECT: Rect = Rect::from_xywh(198, 92, 420, 236);
pub const CURVE_GRAPH_RECT: Rect = Rect::from_xywh(10, 180, 170, 92);
pub const SCOPE_AREA_RECT: Rect = Rect::from_xywh(632, 96, 242, 248);
pub const SCOPE_DUAL_TOP_RECT: Rect = Rect::from_xywh(632, 96, 242, 122);
pub const SCOPE_DUAL_BOT_RECT: Rect = Rect::from_xywh(632, 222, 242, 122);

pub const WHEELS_PANEL_RECT: Rect = Rect::from_xywh(0, 352, 464, 202);
pub const PRIMARIES_PANEL_RECT: Rect = Rect::from_xywh(464, 352, WIN_W - 464, 202);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const WHEEL_RADIUS: i32 = 44;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    OpenImg,
    ExportPng,
    ExportCube,
    ImportCube,
    SaveProj,
    LoadProj,
    Undo,
    Redo,
    ResetAll,
    WipeToggle,
    LutToggle,
    BypassToggle,
    ReloadDemo,

    // Left Panel
    Preset(usize),
    CurveGraph,
    CurvePtSelect(usize),
    CurveDec,
    CurveInc,
    CurveReset,
    PathInput,

    // Right Scopes Panel
    ScopeTab(usize),

    // Center Viewport
    ViewportImage,

    // Bottom 3-Way Color Wheels
    WheelDisc(usize),
    WheelReset(usize),
    WheelXm(usize),
    WheelXp(usize),
    WheelYm(usize),
    WheelYp(usize),
    WheelLm(usize),
    WheelLumaTrack(usize),
    WheelLp(usize),

    // Bottom Primary Controls
    PrimaryDec(usize),
    PrimarySlider(usize),
    PrimaryInc(usize),
}

// --- Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar band) ---
pub const fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

// --- Top Toolbar (`y = 37, h = 24`) ---
pub const fn open_img_rect() -> Rect { Rect::from_xywh(6, 37, 68, 24) }
pub const fn export_png_rect() -> Rect { Rect::from_xywh(78, 37, 72, 24) }
pub const fn export_cube_rect() -> Rect { Rect::from_xywh(154, 37, 76, 24) }
pub const fn import_cube_rect() -> Rect { Rect::from_xywh(234, 37, 76, 24) }
pub const fn save_proj_rect() -> Rect { Rect::from_xywh(314, 37, 44, 24) }
pub const fn load_proj_rect() -> Rect { Rect::from_xywh(362, 37, 44, 24) }

pub const fn undo_rect() -> Rect { Rect::from_xywh(416, 37, 46, 24) }
pub const fn redo_rect() -> Rect { Rect::from_xywh(466, 37, 46, 24) }
pub const fn reset_rect() -> Rect { Rect::from_xywh(516, 37, 48, 24) }

pub const fn wipe_rect() -> Rect { Rect::from_xywh(574, 37, 68, 24) }
pub const fn lut_toggle_rect() -> Rect { Rect::from_xywh(646, 37, 70, 24) }
pub const fn bypass_rect() -> Rect { Rect::from_xywh(720, 37, 76, 24) }
pub const fn demo_rect() -> Rect { Rect::from_xywh(800, 37, 74, 24) }

// --- Left Panel (Presets + Tone Curve + Path) ---
pub const fn preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 89, 86 + row * 24, 85, 21)
}

pub const fn curve_pt_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(10 + (idx as i32) * 34, 276, 32, 20)
}

pub const fn curve_dec_rect() -> Rect { Rect::from_xywh(10, 300, 32, 20) }
pub const fn curve_val_rect() -> Rect { Rect::from_xywh(44, 300, 58, 20) }
pub const fn curve_inc_rect() -> Rect { Rect::from_xywh(104, 300, 32, 20) }
pub const fn curve_reset_rect() -> Rect { Rect::from_xywh(140, 300, 40, 20) }
pub const fn path_input_rect() -> Rect { Rect::from_xywh(10, 325, 170, 22) }

// --- Right Scopes Panel Tabs ---
pub const fn scope_tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(632, 71, 54, 21),
        1 => Rect::from_xywh(689, 71, 62, 21),
        2 => Rect::from_xywh(754, 71, 56, 21),
        _ => Rect::from_xywh(813, 71, 61, 21),
    }
}

// --- Bottom 3-Way Color Wheels (`idx = 0..3`) ---
pub const fn wheel_card_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 150, 358, 146, 190)
}

pub const fn wheel_center(idx: usize) -> (i32, i32) {
    let card = wheel_card_rect(idx);
    (card.left + 73, 427)
}

pub const fn wheel_disc_rect(idx: usize) -> Rect {
    let (cx, cy) = wheel_center(idx);
    Rect::from_xywh(cx - WHEEL_RADIUS, cy - WHEEL_RADIUS, WHEEL_RADIUS * 2, WHEEL_RADIUS * 2)
}

pub const fn wheel_reset_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 122, 361, 20, 18)
}

pub const fn wheel_xm_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 5, 493, 32, 20)
}

pub const fn wheel_xp_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 39, 493, 32, 20)
}

pub const fn wheel_ym_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 75, 493, 32, 20)
}

pub const fn wheel_yp_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 109, 493, 32, 20)
}

pub const fn wheel_lm_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 5, 518, 28, 20)
}

pub const fn wheel_luma_track_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 36, 518, 74, 20)
}

pub const fn wheel_lp_rect(idx: usize) -> Rect {
    let card = wheel_card_rect(idx);
    Rect::from_xywh(card.left + 113, 518, 28, 20)
}

// --- Bottom Primary Controls (`idx = 0..7`) ---
pub const fn primary_row_y(idx: usize) -> i32 {
    377 + (idx as i32) * 24
}

pub const fn primary_label_rect(idx: usize) -> Rect {
    Rect::from_xywh(472, primary_row_y(idx), 84, 20)
}

pub const fn primary_dec_rect(idx: usize) -> Rect {
    Rect::from_xywh(558, primary_row_y(idx), 22, 20)
}

pub const fn primary_slider_rect(idx: usize) -> Rect {
    Rect::from_xywh(584, primary_row_y(idx), 222, 20)
}

pub const fn primary_inc_rect(idx: usize) -> Rect {
    Rect::from_xywh(810, primary_row_y(idx), 22, 20)
}

pub const fn primary_val_rect(idx: usize) -> Rect {
    Rect::from_xywh(836, primary_row_y(idx), 38, 20)
}

// ============================================================================
// Coordinate Mapping & Hit-Testing (Pure Integer)
// ============================================================================

/// Convert pointer `(px, py)` inside wheel `idx` to normalized `(x, y)` in `-100..=100`
/// where `+X` is right and `+Y` is up (screen `-dy`).
pub fn screen_to_wheel_xy(idx: usize, px: i32, py: i32) -> (i16, i16) {
    let (cx, cy) = wheel_center(idx);
    let r = (WHEEL_RADIUS - 4).max(1);
    let nx = (((px - cx) * 100) / r).clamp(-100, 100) as i16;
    let ny = (((cy - py) * 100) / r).clamp(-100, 100) as i16;
    (nx, ny)
}

/// Convert wheel `(x, y)` in `-100..=100` back to screen puck `(px, py)`.
pub fn wheel_xy_to_screen(idx: usize, wx: i16, wy: i16) -> (i32, i32) {
    let (cx, cy) = wheel_center(idx);
    let r = WHEEL_RADIUS - 4;
    let px = cx + ((wx as i32) * r) / 100;
    let py = cy - ((wy as i32) * r) / 100;
    (px, py)
}

/// Convert pointer `px` inside wheel luma track `idx` to luma `-50..=50`.
pub fn screen_to_wheel_luma(idx: usize, px: i32) -> i16 {
    let r = wheel_luma_track_rect(idx);
    let w = (r.width() - 6).max(1);
    let rel = (px - (r.left + 3)).clamp(0, w);
    (((rel * 100) / w) - 50).clamp(-50, 50) as i16
}

/// Convert pointer `px` inside primary slider `idx` to value `-100..=100`.
pub fn screen_to_primary_val(idx: usize, px: i32) -> i16 {
    let r = primary_slider_rect(idx);
    let w = (r.width() - 8).max(1);
    let rel = (px - (r.left + 4)).clamp(0, w);
    (((rel * 200) / w) - 100).clamp(-100, 100) as i16
}

/// Convert pointer `(px, py)` inside `CURVE_GRAPH_RECT` to `(nearest_point_idx, offset_-100..100)`.
pub fn screen_to_curve_point(px: i32, py: i32) -> (usize, i16) {
    let r = CURVE_GRAPH_RECT;
    let pad = 6;
    let inner_w = (r.width() - pad * 2).max(1);
    let inner_h = (r.height() - pad * 2).max(1);
    let rel_x = (px - (r.left + pad)).clamp(0, inner_w);
    let idx = ((rel_x * 4 + inner_w / 2) / inner_w).clamp(0, 4) as usize;

    let rel_y = (py - (r.top + pad)).clamp(0, inner_h);
    // y_q12 from top (4096) down to bottom (0)
    let y_q12 = ((inner_h - rel_y) * 4096) / inner_h;
    let base_q12 = (idx as i32) * 1024;
    let offset = ((y_q12 - base_q12) / 14).clamp(-100, 100) as i16;
    (idx, offset)
}

/// Convert curve offset for point `idx` (`0..5`) into screen `(px, py)` inside `CURVE_GRAPH_RECT`.
pub fn curve_point_to_screen(idx: usize, offset: i16) -> (i32, i32) {
    let r = CURVE_GRAPH_RECT;
    let pad = 6;
    let inner_w = r.width() - pad * 2;
    let inner_h = r.height() - pad * 2;
    let x = r.left + pad + ((idx as i32) * inner_w) / 4;
    let y_q12 = ((idx as i32) * 1024 + (offset as i32) * 14).clamp(0, 4096);
    let y = r.bottom - pad - (y_q12 * inner_h) / 4096;
    (x, y)
}

/// Convert pointer `px` inside `IMAGE_FRAME_RECT` to wipe split percentage `5..=95`.
pub fn screen_to_wipe_pct(px: i32) -> i32 {
    let r = IMAGE_FRAME_RECT;
    let rel = (px - r.left).clamp(0, r.width());
    ((rel * 100) / r.width().max(1)).clamp(5, 95)
}

/// Unified pointer hit-tester matching every interactive UI control and semantic node.
pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    // 1. Top Toolbar
    if open_img_rect().contains_point(x, y) { return Some(UiTarget::OpenImg); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if export_cube_rect().contains_point(x, y) { return Some(UiTarget::ExportCube); }
    if import_cube_rect().contains_point(x, y) { return Some(UiTarget::ImportCube); }
    if save_proj_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_proj_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if reset_rect().contains_point(x, y) { return Some(UiTarget::ResetAll); }
    if wipe_rect().contains_point(x, y) { return Some(UiTarget::WipeToggle); }
    if lut_toggle_rect().contains_point(x, y) { return Some(UiTarget::LutToggle); }
    if bypass_rect().contains_point(x, y) { return Some(UiTarget::BypassToggle); }
    if demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }

    // 2. Left Panel
    for i in 0..PRESET_COUNT {
        if preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }
    if CURVE_GRAPH_RECT.contains_point(x, y) {
        return Some(UiTarget::CurveGraph);
    }
    for i in 0..CURVE_POINTS {
        if curve_pt_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::CurvePtSelect(i));
        }
    }
    if curve_dec_rect().contains_point(x, y) { return Some(UiTarget::CurveDec); }
    if curve_inc_rect().contains_point(x, y) { return Some(UiTarget::CurveInc); }
    if curve_reset_rect().contains_point(x, y) { return Some(UiTarget::CurveReset); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }

    // 3. Right Scopes Panel Tabs
    for i in 0..ScopeMode::ALL.len() {
        if scope_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::ScopeTab(i));
        }
    }

    // 4. Center Cinema Viewport
    if IMAGE_FRAME_RECT.contains_point(x, y) {
        return Some(UiTarget::ViewportImage);
    }

    // 5. Bottom 3-Way Color Wheels
    for i in 0..WheelId::ALL.len() {
        if wheel_reset_rect(i).contains_point(x, y) { return Some(UiTarget::WheelReset(i)); }
        let (cx, cy) = wheel_center(i);
        let dx = x - cx;
        let dy = y - cy;
        if dx * dx + dy * dy <= WHEEL_RADIUS * WHEEL_RADIUS {
            return Some(UiTarget::WheelDisc(i));
        }
        if wheel_xm_rect(i).contains_point(x, y) { return Some(UiTarget::WheelXm(i)); }
        if wheel_xp_rect(i).contains_point(x, y) { return Some(UiTarget::WheelXp(i)); }
        if wheel_ym_rect(i).contains_point(x, y) { return Some(UiTarget::WheelYm(i)); }
        if wheel_yp_rect(i).contains_point(x, y) { return Some(UiTarget::WheelYp(i)); }
        if wheel_lm_rect(i).contains_point(x, y) { return Some(UiTarget::WheelLm(i)); }
        if wheel_luma_track_rect(i).contains_point(x, y) { return Some(UiTarget::WheelLumaTrack(i)); }
        if wheel_lp_rect(i).contains_point(x, y) { return Some(UiTarget::WheelLp(i)); }
    }

    // 6. Bottom Primary Controls
    for i in 0..PRIMARY_COUNT {
        if primary_dec_rect(i).contains_point(x, y) { return Some(UiTarget::PrimaryDec(i)); }
        if primary_slider_rect(i).contains_point(x, y) { return Some(UiTarget::PrimarySlider(i)); }
        if primary_inc_rect(i).contains_point(x, y) { return Some(UiTarget::PrimaryInc(i)); }
    }

    None
}
