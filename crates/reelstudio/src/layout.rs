//! ReelStudio — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{
    BPM_PRESETS, ColorLook, ReelProject, ReframePreset, SafeZone, TitlePosition, TitleTemplate,
    PAN_X_MAX, PAN_X_MIN, PAN_Y_MAX, PAN_Y_MIN, ZOOM_MAX, ZOOM_MIN,
};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_PANEL_RECT: Rect = Rect::from_xywh(0, 68, 274, 342);
pub const STAGE_PANEL_RECT: Rect = Rect::from_xywh(274, 68, 312, 342);
pub const RIGHT_PANEL_RECT: Rect = Rect::from_xywh(586, 68, WIN_W - 586, 342);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 410, WIN_W, 144);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

/// Centered 9:16 Vertical Phone Stage (`162 x 288` exact 9:16 integer ratio).
pub const PHONE_BEZEL_RECT: Rect = Rect::from_xywh(341, 91, 178, 302);
pub const PHONE_SCREEN_RECT: Rect = Rect::from_xywh(349, 98, 162, 288);

/// Multi-track timeline lane geometry (`x = 96..872`, width `776`).
pub const LANE_LEFT: i32 = 96;
pub const LANE_WIDTH: i32 = 776;
pub const RULER_RECT: Rect = Rect::from_xywh(LANE_LEFT, 442, LANE_WIDTH, 16);
pub const VIDEO_TRACK_RECT: Rect = Rect::from_xywh(LANE_LEFT, 460, LANE_WIDTH, 30);
pub const CAPTION_TRACK_RECT: Rect = Rect::from_xywh(LANE_LEFT, 493, LANE_WIDTH, 26);
pub const AUDIO_TRACK_RECT: Rect = Rect::from_xywh(LANE_LEFT, 522, LANE_WIDTH, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewProj,
    SaveProj,
    LoadProj,
    ExportGif,
    ExportPng,
    ExportSrt,
    ExportFfmpeg,
    Undo,
    Redo,
    SafeZoneBtn(usize),
    LoopToggle,
    ReloadDemo,
    PlayPause,

    // Left Reframe & Color Look Panel
    ReframePresetBtn(usize),
    PanXTrack,
    PanXDec,
    PanXInc,
    PanYTrack,
    PanYDec,
    PanYInc,
    ZoomTrack,
    ZoomDec,
    ZoomInc,
    ColorLookBtn(usize),

    // Center 9:16 Vertical Stage
    PhoneStage,

    // Right Hook / Captions / Project Panel
    HookInput,
    CaptionInput,
    TemplateBtn(usize),
    PositionBtn(usize),
    ProjectPathInput,

    // Bottom Multi-Track Beat-Sync Timeline
    TlStart,
    TlPrevClip,
    TlNextClip,
    TlAddClip,
    TlDupClip,
    TlDelClip,
    TlTrimShorter,
    TlTrimLonger,
    BpmBtn(usize),
    BeatSnapToggle,
    SnapCutBtn,
    TimelineRuler,
    ClipBar(usize),
}

// ============================================================================
// Root App Command Controller (`NID_APP_CTL = 1`) in titlebar band
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 800, 24) }

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 38, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(47, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(94, 37, 44, 26) }

pub fn export_gif_rect() -> Rect { Rect::from_xywh(148, 37, 40, 26) }
pub fn export_png_rect() -> Rect { Rect::from_xywh(191, 37, 44, 26) }
pub fn export_srt_rect() -> Rect { Rect::from_xywh(238, 37, 42, 26) }
pub fn export_ffmpeg_rect() -> Rect { Rect::from_xywh(283, 37, 62, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(355, 37, 46, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(404, 37, 46, 26) }

pub fn safe_zone_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(460, 37, 54, 26),
        1 => Rect::from_xywh(517, 37, 48, 26),
        2 => Rect::from_xywh(568, 37, 54, 26),
        _ => Rect::from_xywh(625, 37, 34, 26),
    }
}

pub fn loop_rect() -> Rect { Rect::from_xywh(669, 37, 46, 26) }
pub fn demo_rect() -> Rect { Rect::from_xywh(718, 37, 52, 26) }
pub fn play_rect() -> Rect { Rect::from_xywh(774, 37, 98, 26) }

// ============================================================================
// Left Reframe & Look Panel (`x = 0..274`, `y = 68..410`)
// ============================================================================

pub fn reframe_preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 94, 62, 24),
        1 => Rect::from_xywh(73, 94, 62, 24),
        2 => Rect::from_xywh(138, 94, 62, 24),
        _ => Rect::from_xywh(203, 94, 63, 24),
    }
}

pub fn pan_x_track_rect() -> Rect { Rect::from_xywh(58, 127, 134, 24) }
pub fn pan_x_dec_rect() -> Rect { Rect::from_xywh(196, 127, 32, 24) }
pub fn pan_x_inc_rect() -> Rect { Rect::from_xywh(232, 127, 34, 24) }

pub fn pan_y_track_rect() -> Rect { Rect::from_xywh(58, 159, 134, 24) }
pub fn pan_y_dec_rect() -> Rect { Rect::from_xywh(196, 159, 32, 24) }
pub fn pan_y_inc_rect() -> Rect { Rect::from_xywh(232, 159, 34, 24) }

pub fn zoom_track_rect() -> Rect { Rect::from_xywh(58, 191, 134, 24) }
pub fn zoom_dec_rect() -> Rect { Rect::from_xywh(196, 191, 32, 24) }
pub fn zoom_inc_rect() -> Rect { Rect::from_xywh(232, 191, 34, 24) }

pub fn color_look_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 250, 83, 25),
        1 => Rect::from_xywh(95, 250, 83, 25),
        2 => Rect::from_xywh(182, 250, 84, 25),
        3 => Rect::from_xywh(8, 281, 127, 25),
        _ => Rect::from_xywh(139, 281, 127, 25),
    }
}

pub fn minimap_card_rect() -> Rect { Rect::from_xywh(8, 320, 258, 84) }
pub fn minimap_box_rect() -> Rect { Rect::from_xywh(14, 342, 96, 54) }

// ============================================================================
// Right Hook Titles, Captions & Project Panel (`x = 586..880`, `y = 68..410`)
// ============================================================================

pub fn hook_input_rect() -> Rect { Rect::from_xywh(594, 93, 278, 26) }
pub fn caption_input_rect() -> Rect { Rect::from_xywh(594, 144, 278, 26) }

pub fn template_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(594 + col * 142, 196 + row * 30, 136, 25)
}

pub fn position_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(594, 278, 88, 25),
        1 => Rect::from_xywh(688, 278, 90, 25),
        _ => Rect::from_xywh(784, 278, 88, 25),
    }
}

pub fn project_path_rect() -> Rect { Rect::from_xywh(594, 335, 278, 26) }
pub fn export_summary_rect() -> Rect { Rect::from_xywh(594, 367, 278, 37) }

// ============================================================================
// Bottom Multi-Track Beat-Sync Timeline (`x = 0..880`, `y = 410..554`)
// ============================================================================

pub fn tl_start_rect() -> Rect { Rect::from_xywh(8, 414, 28, 24) }
pub fn tl_prev_rect() -> Rect { Rect::from_xywh(39, 414, 28, 24) }
pub fn tl_next_rect() -> Rect { Rect::from_xywh(70, 414, 28, 24) }
pub fn tl_add_rect() -> Rect { Rect::from_xywh(104, 414, 54, 24) }
pub fn tl_dup_rect() -> Rect { Rect::from_xywh(161, 414, 42, 24) }
pub fn tl_del_rect() -> Rect { Rect::from_xywh(206, 414, 40, 24) }
pub fn tl_trim_shorter_rect() -> Rect { Rect::from_xywh(252, 414, 52, 24) }
pub fn tl_trim_longer_rect() -> Rect { Rect::from_xywh(307, 414, 52, 24) }

pub fn tl_timecode_rect() -> Rect { Rect::from_xywh(366, 414, 152, 24) }

pub fn bpm_rect(idx: usize) -> Rect {
    Rect::from_xywh(556 + (idx as i32) * 41, 414, 38, 24)
}

pub fn beat_snap_rect() -> Rect { Rect::from_xywh(682, 414, 88, 24) }
pub fn snap_cut_rect() -> Rect { Rect::from_xywh(774, 414, 98, 24) }

// ============================================================================
// Timeline & Slider Coordinate Mappers (Pure Integer)
// ============================================================================

/// Map global timestamp `ms` to pixel x coordinate inside `LANE_LEFT..LANE_LEFT + LANE_WIDTH`.
pub fn ms_to_lane_x(ms: u32, total_ms: u32) -> i32 {
    let t = total_ms.max(1) as i64;
    let x = LANE_LEFT + ((ms.min(total_ms) as i64 * LANE_WIDTH as i64) / t) as i32;
    x.clamp(LANE_LEFT, LANE_LEFT + LANE_WIDTH)
}

/// Map pixel x coordinate inside timeline lane back to global timestamp `ms`.
pub fn lane_x_to_ms(x: i32, total_ms: u32) -> u32 {
    let rel = (x - LANE_LEFT).clamp(0, LANE_WIDTH) as i64;
    ((rel * total_ms.max(1) as i64) / (LANE_WIDTH as i64)) as u32
}

/// Compute proportional bounding rectangle of clip `idx` inside `VIDEO_TRACK_RECT`.
pub fn clip_bar_rect(project: &ReelProject, idx: usize) -> Rect {
    let total = project.total_duration_ms();
    let Some((start, end)) = project.clip_range_ms(idx) else {
        return Rect::from_xywh(LANE_LEFT, VIDEO_TRACK_RECT.top + 2, 16, VIDEO_TRACK_RECT.height() - 4);
    };
    let x0 = ms_to_lane_x(start, total);
    let x1 = ms_to_lane_x(end, total);
    let left = (x0 + 1).min(LANE_LEFT + LANE_WIDTH - 6);
    let right = (x1 - 1).max(left + 6).min(LANE_LEFT + LANE_WIDTH);
    Rect::new(left, VIDEO_TRACK_RECT.top + 2, right, VIDEO_TRACK_RECT.bottom - 2)
}

/// Compute aligned caption pill rectangle of clip `idx` inside `CAPTION_TRACK_RECT`.
pub fn caption_bar_rect(project: &ReelProject, idx: usize) -> Rect {
    let v = clip_bar_rect(project, idx);
    Rect::new(v.left, CAPTION_TRACK_RECT.top + 2, v.right, CAPTION_TRACK_RECT.bottom - 2)
}

/// Map a pointer X coordinate inside a horizontal slider track to `[min_v, max_v]`.
pub fn track_x_to_value(x: i32, track: Rect, min_v: i32, max_v: i32) -> i32 {
    let w = (track.width() - 8).max(1);
    let rel = (x - (track.left + 4)).clamp(0, w);
    min_v + (rel * (max_v - min_v) + w / 2) / w
}

pub fn pan_x_from_track(x: i32) -> i32 {
    track_x_to_value(x, pan_x_track_rect(), PAN_X_MIN, PAN_X_MAX)
}

pub fn pan_y_from_track(x: i32) -> i32 {
    track_x_to_value(x, pan_y_track_rect(), PAN_Y_MIN, PAN_Y_MAX)
}

pub fn zoom_from_track(x: i32) -> i32 {
    track_x_to_value(x, zoom_track_rect(), ZOOM_MIN, ZOOM_MAX)
}

/// Hit-test a window-relative `(x, y)` point against all interactive UI controls.
pub fn hit_ui(x: i32, y: i32, project: &ReelProject) -> Option<UiTarget> {
    // 1. Top Toolbar
    if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewProj); }
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
    if export_gif_rect().contains_point(x, y) { return Some(UiTarget::ExportGif); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if export_srt_rect().contains_point(x, y) { return Some(UiTarget::ExportSrt); }
    if export_ffmpeg_rect().contains_point(x, y) { return Some(UiTarget::ExportFfmpeg); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    for i in 0..SafeZone::ALL.len() {
        if safe_zone_rect(i).contains_point(x, y) {
            return Some(UiTarget::SafeZoneBtn(i));
        }
    }
    if loop_rect().contains_point(x, y) { return Some(UiTarget::LoopToggle); }
    if demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if play_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }

    // 2. Left Reframe & Color Look Panel
    for i in 0..ReframePreset::ALL.len() {
        if reframe_preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::ReframePresetBtn(i));
        }
    }
    if pan_x_track_rect().contains_point(x, y) { return Some(UiTarget::PanXTrack); }
    if pan_x_dec_rect().contains_point(x, y) { return Some(UiTarget::PanXDec); }
    if pan_x_inc_rect().contains_point(x, y) { return Some(UiTarget::PanXInc); }
    if pan_y_track_rect().contains_point(x, y) { return Some(UiTarget::PanYTrack); }
    if pan_y_dec_rect().contains_point(x, y) { return Some(UiTarget::PanYDec); }
    if pan_y_inc_rect().contains_point(x, y) { return Some(UiTarget::PanYInc); }
    if zoom_track_rect().contains_point(x, y) { return Some(UiTarget::ZoomTrack); }
    if zoom_dec_rect().contains_point(x, y) { return Some(UiTarget::ZoomDec); }
    if zoom_inc_rect().contains_point(x, y) { return Some(UiTarget::ZoomInc); }
    for i in 0..ColorLook::ALL.len() {
        if color_look_rect(i).contains_point(x, y) {
            return Some(UiTarget::ColorLookBtn(i));
        }
    }

    // 3. Center 9:16 Phone Stage
    if PHONE_SCREEN_RECT.contains_point(x, y) {
        return Some(UiTarget::PhoneStage);
    }

    // 4. Right Hook Titles, Captions & Project Panel
    if hook_input_rect().contains_point(x, y) { return Some(UiTarget::HookInput); }
    if caption_input_rect().contains_point(x, y) { return Some(UiTarget::CaptionInput); }
    for i in 0..TitleTemplate::ALL.len() {
        if template_rect(i).contains_point(x, y) {
            return Some(UiTarget::TemplateBtn(i));
        }
    }
    for i in 0..TitlePosition::ALL.len() {
        if position_rect(i).contains_point(x, y) {
            return Some(UiTarget::PositionBtn(i));
        }
    }
    if project_path_rect().contains_point(x, y) { return Some(UiTarget::ProjectPathInput); }

    // 5. Bottom Multi-Track Beat-Sync Timeline
    if tl_start_rect().contains_point(x, y) { return Some(UiTarget::TlStart); }
    if tl_prev_rect().contains_point(x, y) { return Some(UiTarget::TlPrevClip); }
    if tl_next_rect().contains_point(x, y) { return Some(UiTarget::TlNextClip); }
    if tl_add_rect().contains_point(x, y) { return Some(UiTarget::TlAddClip); }
    if tl_dup_rect().contains_point(x, y) { return Some(UiTarget::TlDupClip); }
    if tl_del_rect().contains_point(x, y) { return Some(UiTarget::TlDelClip); }
    if tl_trim_shorter_rect().contains_point(x, y) { return Some(UiTarget::TlTrimShorter); }
    if tl_trim_longer_rect().contains_point(x, y) { return Some(UiTarget::TlTrimLonger); }
    for i in 0..BPM_PRESETS.len() {
        if bpm_rect(i).contains_point(x, y) {
            return Some(UiTarget::BpmBtn(i));
        }
    }
    if beat_snap_rect().contains_point(x, y) { return Some(UiTarget::BeatSnapToggle); }
    if snap_cut_rect().contains_point(x, y) { return Some(UiTarget::SnapCutBtn); }

    if RULER_RECT.contains_point(x, y) || AUDIO_TRACK_RECT.contains_point(x, y) {
        return Some(UiTarget::TimelineRuler);
    }
    for i in 0..project.clips.len() {
        if clip_bar_rect(project, i).contains_point(x, y)
            || caption_bar_rect(project, i).contains_point(x, y)
        {
            return Some(UiTarget::ClipBar(i));
        }
    }

    None
}
