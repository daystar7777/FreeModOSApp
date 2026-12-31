//! ScreenCraft — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared identically by `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::compositor::ZoomCrop;
use crate::model::{
    FPS_OPTIONS, HUD_PRESETS, OUT_H, OUT_W, PADDING_OPTIONS, RADIUS_OPTIONS, SpeedMode, Wallpaper,
    ZOOM_PRESETS,
};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H)
}

pub fn timeline_strip_rect() -> Rect {
    Rect::from_xywh(8, 452, 864, 98)
}
pub const STYLE_PANEL_RECT: Rect = Rect::from_xywh(0, 68, 172, 352);
pub const STAGE_RECT: Rect = Rect::from_xywh(172, 68, 496, 352);
pub const STAGE_IMG_RECT: Rect = Rect::from_xywh(188, 98, 464, 290); // exact 16:10
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(668, 68, WIN_W - 668, 352);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 420, WIN_W, 134);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    ImportPng,
    CaptureFrame,
    SaveProject,
    LoadProject,
    ExportGif,
    ExportFramePng,
    ExportStripPng,
    ExportMp4Script,
    Undo,
    Redo,
    ReloadDemo,
    Fps(usize),
    LoopToggle,
    PlayPause,

    // Left Presentation Style Panel
    Wallpaper(usize),
    Padding(usize),
    Radius(usize),
    DropShadowToggle,
    TitleChromeToggle,
    ProjectPathInput,

    // Right Cursor, Zoom & HUD Inspector
    ZoomPreset(usize),
    ZoomAutoEase,
    ClickRippleToggle,
    CenterCursor,
    HudPreset(usize),
    HudInput,
    TrimIn,
    TrimOut,
    TrimFull,
    Speed(usize),
    ImportPathInput,

    // Bottom Timeline
    FirstFrame,
    PrevFrame,
    NextFrame,
    LastFrame,
    DupFrame,
    DelFrame,
    MoveFrameLeft,
    MoveFrameRight,
    FrameCard(usize),

    // Center Preview Stage
    Stage,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn import_png_rect() -> Rect { Rect::from_xywh(8, 37, 76, 26) }
pub fn capture_btn_rect() -> Rect { Rect::from_xywh(88, 37, 68, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(160, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(208, 37, 44, 26) }

pub fn export_gif_rect() -> Rect { Rect::from_xywh(263, 37, 42, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(309, 37, 44, 26) }
pub fn export_strip_rect() -> Rect { Rect::from_xywh(357, 37, 46, 26) }
pub fn export_mp4_rect() -> Rect { Rect::from_xywh(407, 37, 58, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(476, 37, 46, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(526, 37, 46, 26) }
pub fn demo_rect() -> Rect { Rect::from_xywh(576, 37, 48, 26) }

pub fn fps_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(635, 37, 30, 26),
        1 => Rect::from_xywh(669, 37, 34, 26),
        _ => Rect::from_xywh(707, 37, 34, 26),
    }
}
pub fn loop_rect() -> Rect { Rect::from_xywh(746, 37, 44, 26) }
pub fn play_rect() -> Rect { Rect::from_xywh(796, 37, 76, 26) }

// ============================================================================
// Left Presentation Style Panel (`x = 0..172`, `y = 68..420`)
// ============================================================================

pub fn wallpaper_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 80, 94 + row * 32, 76, 26)
}

pub fn padding_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 40, 214, 36, 24)
}

pub fn radius_rect(idx: usize) -> Rect {
    Rect::from_xywh(8 + (idx as i32) * 54, 264, 50, 24)
}

pub fn drop_shadow_rect() -> Rect { Rect::from_xywh(8, 298, 156, 24) }
pub fn title_chrome_rect() -> Rect { Rect::from_xywh(8, 328, 156, 24) }
pub fn project_path_rect() -> Rect { Rect::from_xywh(8, 380, 156, 24) }

// ============================================================================
// Right Inspector (`x = 668..880`, `y = 68..420`)
// ============================================================================

pub fn zoom_preset_rect(idx: usize) -> Rect {
    Rect::from_xywh(676 + (idx as i32) * 50, 94, 46, 24)
}
pub fn zoom_auto_rect() -> Rect { Rect::from_xywh(676, 124, 96, 24) }
pub fn click_ripple_rect() -> Rect { Rect::from_xywh(776, 124, 96, 24) }
pub fn center_cursor_rect() -> Rect { Rect::from_xywh(810, 154, 62, 22) }

pub fn hud_preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(676, 204, 40, 24),
        1 => Rect::from_xywh(720, 204, 50, 24),
        2 => Rect::from_xywh(774, 204, 50, 24),
        _ => Rect::from_xywh(828, 204, 44, 24),
    }
}
pub fn hud_input_rect() -> Rect { Rect::from_xywh(676, 234, 196, 26) }

pub fn trim_in_rect() -> Rect { Rect::from_xywh(676, 290, 62, 24) }
pub fn trim_out_rect() -> Rect { Rect::from_xywh(742, 290, 66, 24) }
pub fn trim_full_rect() -> Rect { Rect::from_xywh(812, 290, 60, 24) }

pub fn speed_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(676, 320, 62, 24),
        1 => Rect::from_xywh(742, 320, 62, 24),
        _ => Rect::from_xywh(808, 320, 64, 24),
    }
}

pub fn import_path_rect() -> Rect { Rect::from_xywh(676, 380, 196, 24) }

// ============================================================================
// Bottom Frame Strip Timeline (`x = 0..880`, `y = 420..554`)
// ============================================================================

pub fn first_frame_rect() -> Rect { Rect::from_xywh(8, 425, 28, 24) }
pub fn prev_frame_rect() -> Rect { Rect::from_xywh(40, 425, 28, 24) }
pub fn next_frame_rect() -> Rect { Rect::from_xywh(72, 425, 28, 24) }
pub fn last_frame_rect() -> Rect { Rect::from_xywh(104, 425, 28, 24) }

pub fn dup_frame_rect() -> Rect { Rect::from_xywh(142, 425, 74, 24) }
pub fn del_frame_rect() -> Rect { Rect::from_xywh(220, 425, 72, 24) }
pub fn move_left_rect() -> Rect { Rect::from_xywh(296, 425, 58, 24) }
pub fn move_right_rect() -> Rect { Rect::from_xywh(358, 425, 58, 24) }

pub fn frame_card_rect(slot: usize) -> Rect {
    Rect::from_xywh(12 + (slot as i32) * 86, 456, 82, 90)
}

/// Map a window pointer `(px, py)` inside `STAGE_IMG_RECT` back through the active
/// camera `ZoomCrop` into unzoomed output-canvas coordinates `(cx, cy)` (`0..OUT_W`, `0..OUT_H`).
pub fn screen_to_canvas_point(px: i32, py: i32, crop: ZoomCrop) -> Option<(i32, i32)> {
    if !STAGE_IMG_RECT.contains_point(px, py) {
        return None;
    }
    let rx = px - STAGE_IMG_RECT.left;
    let ry = py - STAGE_IMG_RECT.top;
    let sw = STAGE_IMG_RECT.width().max(1);
    let sh = STAGE_IMG_RECT.height().max(1);

    let ox = (rx * OUT_W as i32) / sw;
    let oy = (ry * OUT_H as i32) / sh;

    let ux = crop.x + (ox * crop.w) / (OUT_W as i32);
    let uy = crop.y + (oy * crop.h) / (OUT_H as i32);
    Some((
        ux.clamp(0, OUT_W as i32 - 1),
        uy.clamp(0, OUT_H as i32 - 1),
    ))
}

/// Deterministic hit-testing across all toolbar, panel, inspector, timeline, and stage rects.
pub fn hit_ui(x: i32, y: i32, visible_cards: usize) -> Option<UiTarget> {
    if STAGE_IMG_RECT.contains_point(x, y) {
        return Some(UiTarget::Stage);
    }

    // Top toolbar
    if import_png_rect().contains_point(x, y) { return Some(UiTarget::ImportPng); }
    if capture_btn_rect().contains_point(x, y) { return Some(UiTarget::CaptureFrame); }
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProject); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProject); }
    if export_gif_rect().contains_point(x, y) { return Some(UiTarget::ExportGif); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportFramePng); }
    if export_strip_rect().contains_point(x, y) { return Some(UiTarget::ExportStripPng); }
    if export_mp4_rect().contains_point(x, y) { return Some(UiTarget::ExportMp4Script); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    for i in 0..FPS_OPTIONS.len() {
        if fps_rect(i).contains_point(x, y) { return Some(UiTarget::Fps(i)); }
    }
    if loop_rect().contains_point(x, y) { return Some(UiTarget::LoopToggle); }
    if play_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }

    // Left Style Panel
    for i in 0..Wallpaper::ALL.len() {
        if wallpaper_rect(i).contains_point(x, y) { return Some(UiTarget::Wallpaper(i)); }
    }
    for i in 0..PADDING_OPTIONS.len() {
        if padding_rect(i).contains_point(x, y) { return Some(UiTarget::Padding(i)); }
    }
    for i in 0..RADIUS_OPTIONS.len() {
        if radius_rect(i).contains_point(x, y) { return Some(UiTarget::Radius(i)); }
    }
    if drop_shadow_rect().contains_point(x, y) { return Some(UiTarget::DropShadowToggle); }
    if title_chrome_rect().contains_point(x, y) { return Some(UiTarget::TitleChromeToggle); }
    if project_path_rect().contains_point(x, y) { return Some(UiTarget::ProjectPathInput); }

    // Right Inspector
    for i in 0..ZOOM_PRESETS.len() {
        if zoom_preset_rect(i).contains_point(x, y) { return Some(UiTarget::ZoomPreset(i)); }
    }
    if zoom_auto_rect().contains_point(x, y) { return Some(UiTarget::ZoomAutoEase); }
    if click_ripple_rect().contains_point(x, y) { return Some(UiTarget::ClickRippleToggle); }
    if center_cursor_rect().contains_point(x, y) { return Some(UiTarget::CenterCursor); }
    for i in 0..HUD_PRESETS.len() {
        if hud_preset_rect(i).contains_point(x, y) { return Some(UiTarget::HudPreset(i)); }
    }
    if hud_input_rect().contains_point(x, y) { return Some(UiTarget::HudInput); }
    if trim_in_rect().contains_point(x, y) { return Some(UiTarget::TrimIn); }
    if trim_out_rect().contains_point(x, y) { return Some(UiTarget::TrimOut); }
    if trim_full_rect().contains_point(x, y) { return Some(UiTarget::TrimFull); }
    for i in 0..SpeedMode::ALL.len() {
        if speed_rect(i).contains_point(x, y) { return Some(UiTarget::Speed(i)); }
    }
    if import_path_rect().contains_point(x, y) { return Some(UiTarget::ImportPathInput); }

    // Bottom Timeline
    if first_frame_rect().contains_point(x, y) { return Some(UiTarget::FirstFrame); }
    if prev_frame_rect().contains_point(x, y) { return Some(UiTarget::PrevFrame); }
    if next_frame_rect().contains_point(x, y) { return Some(UiTarget::NextFrame); }
    if last_frame_rect().contains_point(x, y) { return Some(UiTarget::LastFrame); }
    if dup_frame_rect().contains_point(x, y) { return Some(UiTarget::DupFrame); }
    if del_frame_rect().contains_point(x, y) { return Some(UiTarget::DelFrame); }
    if move_left_rect().contains_point(x, y) { return Some(UiTarget::MoveFrameLeft); }
    if move_right_rect().contains_point(x, y) { return Some(UiTarget::MoveFrameRight); }
    for slot in 0..visible_cards {
        if frame_card_rect(slot).contains_point(x, y) {
            return Some(UiTarget::FrameCard(slot));
        }
    }

    None
}
