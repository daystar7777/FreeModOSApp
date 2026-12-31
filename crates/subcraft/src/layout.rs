//! SubCraft — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared verbatim by `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::engine::MAX_VISIBLE_CUE_ROWS;
use crate::model::{AspectMode, Cue};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const CUE_PANEL_RECT: Rect = Rect::from_xywh(0, 68, 388, 356);
pub const RIGHT_PANEL_RECT: Rect = Rect::from_xywh(388, 68, WIN_W - 388, 356);
pub const STAGE_PANEL_RECT: Rect = Rect::from_xywh(394, 72, 478, 204);
pub const STAGE_VIEWPORT_RECT: Rect = Rect::from_xywh(396, 96, 474, 178);
pub const INSPECTOR_PANEL_RECT: Rect = Rect::from_xywh(394, 279, 478, 142);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 424, WIN_W, 130);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewProj,
    SaveProj,
    LoadProj,
    ExportSrt,
    ExportAss,
    ExportVtt,
    ExportFfmpeg,
    Undo,
    Redo,
    ShiftMinus,
    ShiftPlus,
    Aspect16x9,
    Aspect9x16,
    ToggleBox,
    ToggleKaraoke,
    PlayPause,

    // Left Cue List
    SearchInput,
    ClearSearch,
    ReloadDemo,
    AddCue,
    DupCue,
    DelCue,
    SplitCue,
    MergeCue,
    ScrollUp,
    ScrollDown,
    CueRow(usize), // visible row index 0..MAX_VISIBLE_CUE_ROWS

    // Right Stage & Inspector
    Align(usize),  // 0=Top, 1=Center, 2=Bottom
    StagePreview,
    Preset(usize), // 0..4
    StartMinus,
    StartPlus,
    EndMinus,
    EndPlus,
    CueTextInput,
    PathInput,

    // Bottom Waveform Timeline
    SeekStart,
    PrevCue,
    NextCue,
    SeekEnd,
    ZoomOut,
    ZoomIn,
    WaveformScrub,
    TimelineCueBlock(usize), // cue index in doc.cues
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H) }

pub fn new_btn_rect() -> Rect { Rect::from_xywh(8, 37, 40, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(52, 37, 44, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(100, 37, 44, 26) }

pub fn export_srt_rect() -> Rect { Rect::from_xywh(154, 37, 40, 26) }
pub fn export_ass_rect() -> Rect { Rect::from_xywh(198, 37, 40, 26) }
pub fn export_vtt_rect() -> Rect { Rect::from_xywh(242, 37, 40, 26) }
pub fn export_ffmpeg_rect() -> Rect { Rect::from_xywh(286, 37, 58, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(354, 37, 46, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(404, 37, 46, 26) }

pub fn shift_minus_rect() -> Rect { Rect::from_xywh(460, 37, 46, 26) }
pub fn shift_plus_rect() -> Rect { Rect::from_xywh(510, 37, 46, 26) }

pub fn aspect_16_9_rect() -> Rect { Rect::from_xywh(566, 37, 44, 26) }
pub fn aspect_9_16_rect() -> Rect { Rect::from_xywh(614, 37, 44, 26) }
pub fn toggle_box_rect() -> Rect { Rect::from_xywh(662, 37, 42, 26) }
pub fn toggle_karaoke_rect() -> Rect { Rect::from_xywh(708, 37, 62, 26) }

pub fn play_rect() -> Rect { Rect::from_xywh(780, 37, 92, 26) }

// ============================================================================
// Left Cue List Panel (`x = 0..388`, `y = 68..424`)
// ============================================================================

pub fn search_input_rect() -> Rect { Rect::from_xywh(8, 74, 254, 26) }
pub fn clear_search_rect() -> Rect { Rect::from_xywh(266, 74, 46, 26) }
pub fn reload_demo_rect() -> Rect { Rect::from_xywh(316, 74, 64, 26) }

pub fn add_cue_rect() -> Rect { Rect::from_xywh(8, 106, 54, 24) }
pub fn dup_cue_rect() -> Rect { Rect::from_xywh(66, 106, 44, 24) }
pub fn del_cue_rect() -> Rect { Rect::from_xywh(114, 106, 42, 24) }
pub fn split_cue_rect() -> Rect { Rect::from_xywh(160, 106, 48, 24) }
pub fn merge_cue_rect() -> Rect { Rect::from_xywh(212, 106, 54, 24) }
pub fn scroll_up_rect() -> Rect { Rect::from_xywh(324, 106, 26, 24) }
pub fn scroll_down_rect() -> Rect { Rect::from_xywh(354, 106, 26, 24) }

pub fn cue_header_rect() -> Rect { Rect::from_xywh(8, 134, 372, 18) }

pub fn cue_list_rect() -> Rect { Rect::from_xywh(8, 155, 372, 261) }

pub fn cue_row_rect(vis_row: usize) -> Rect {
    Rect::from_xywh(8, 155 + (vis_row as i32) * 33, 372, 30)
}

// ============================================================================
// Right Live Stage Preview & Inspector (`x = 388..880`, `y = 68..424`)
// ============================================================================

pub fn align_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(738 + (idx as i32) * 45, 73, 42, 20)
}

/// Exact integer aspect-locked video frame inside `STAGE_VIEWPORT_RECT`.
pub fn stage_frame_rect(aspect: AspectMode) -> Rect {
    let vp = STAGE_VIEWPORT_RECT;
    match aspect {
        AspectMode::Wide16x9 => {
            // 304 x 171 is exact 16:9 inside 474 x 178
            let w = 304;
            let h = 171;
            let x = vp.left + (vp.width() - w) / 2;
            let y = vp.top + (vp.height() - h) / 2;
            Rect::from_xywh(x, y, w, h)
        }
        AspectMode::Shorts9x16 => {
            // 99 x 176 is exact 9:16 inside 474 x 178
            let w = 99;
            let h = 176;
            let x = vp.left + (vp.width() - w) / 2;
            let y = vp.top + (vp.height() - h) / 2;
            Rect::from_xywh(x, y, w, h)
        }
    }
}

pub fn preset_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(398 + (idx as i32) * 118, 283, 114, 24)
}

pub fn start_minus_rect() -> Rect { Rect::from_xywh(398, 312, 30, 24) }
pub fn start_val_rect() -> Rect { Rect::from_xywh(430, 312, 74, 24) }
pub fn start_plus_rect() -> Rect { Rect::from_xywh(506, 312, 30, 24) }

pub fn end_minus_rect() -> Rect { Rect::from_xywh(544, 312, 30, 24) }
pub fn end_val_rect() -> Rect { Rect::from_xywh(576, 312, 74, 24) }
pub fn end_plus_rect() -> Rect { Rect::from_xywh(652, 312, 30, 24) }

pub fn cps_badge_rect() -> Rect { Rect::from_xywh(690, 312, 178, 24) }

pub fn cue_text_input_rect() -> Rect { Rect::from_xywh(446, 341, 422, 46) }
pub fn path_input_rect() -> Rect { Rect::from_xywh(446, 392, 422, 26) }

// ============================================================================
// Bottom Audio Waveform Timeline Strip (`x = 0..880`, `y = 424..554`)
// ============================================================================

pub fn timecode_pill_rect() -> Rect { Rect::from_xywh(8, 428, 190, 22) }
pub fn seek_start_rect() -> Rect { Rect::from_xywh(204, 428, 32, 22) }
pub fn prev_cue_rect() -> Rect { Rect::from_xywh(240, 428, 32, 22) }
pub fn next_cue_rect() -> Rect { Rect::from_xywh(276, 428, 32, 22) }
pub fn seek_end_rect() -> Rect { Rect::from_xywh(312, 428, 32, 22) }

pub fn zoom_out_rect() -> Rect { Rect::from_xywh(354, 428, 30, 22) }
pub fn zoom_label_rect() -> Rect { Rect::from_xywh(386, 428, 42, 22) }
pub fn zoom_in_rect() -> Rect { Rect::from_xywh(430, 428, 30, 22) }

pub fn ruler_rect() -> Rect { Rect::from_xywh(10, 454, 860, 16) }
pub fn waveform_rect() -> Rect { Rect::from_xywh(10, 471, 860, 44) }
pub fn cue_track_rect() -> Rect { Rect::from_xywh(10, 517, 860, 30) }
pub fn timeline_interactive_rect() -> Rect { Rect::from_xywh(10, 454, 860, 93) }

/// Map a timestamp `ms` to pixel X inside the timeline track `[left..right]`.
pub fn timeline_ms_to_x(ms: u32, view_start_ms: u32, view_dur_ms: u32) -> i32 {
    let lane = waveform_rect();
    let dur = view_dur_ms.max(1) as i64;
    let rel = ms as i64 - view_start_ms as i64;
    let px = (rel * lane.width() as i64) / dur;
    lane.left + (px as i32)
}

/// Map a pointer X inside the timeline track to a timestamp in milliseconds.
pub fn timeline_x_to_ms(x: i32, view_start_ms: u32, view_dur_ms: u32) -> u32 {
    let lane = waveform_rect();
    let clamped = (x - lane.left).clamp(0, lane.width()) as u64;
    let w = lane.width().max(1) as u64;
    view_start_ms.saturating_add(((clamped * view_dur_ms as u64) / w) as u32)
}

/// Compute the clipped screen rectangle for a cue block in the bottom cue track.
pub fn cue_block_rect(cue: &Cue, view_start_ms: u32, view_dur_ms: u32) -> Option<Rect> {
    let lane = cue_track_rect();
    let view_end_ms = view_start_ms.saturating_add(view_dur_ms);
    if cue.end_ms <= view_start_ms || cue.start_ms >= view_end_ms {
        return None;
    }
    let x0 = timeline_ms_to_x(cue.start_ms, view_start_ms, view_dur_ms).clamp(lane.left, lane.right);
    let x1 = timeline_ms_to_x(cue.end_ms, view_start_ms, view_dur_ms).clamp(lane.left, lane.right);
    let right = x1.max(x0 + 4).min(lane.right);
    if right <= x0 {
        return None;
    }
    Some(Rect::new(x0, lane.top + 2, right, lane.bottom - 2))
}

/// Unified deterministic hit-test across all UI controls.
pub fn hit_ui(
    x: i32,
    y: i32,
    visible_rows: usize,
    cues: &[Cue],
    view_start_ms: u32,
    view_dur_ms: u32,
) -> Option<UiTarget> {
    // Toolbar
    if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewProj); }
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
    if export_srt_rect().contains_point(x, y) { return Some(UiTarget::ExportSrt); }
    if export_ass_rect().contains_point(x, y) { return Some(UiTarget::ExportAss); }
    if export_vtt_rect().contains_point(x, y) { return Some(UiTarget::ExportVtt); }
    if export_ffmpeg_rect().contains_point(x, y) { return Some(UiTarget::ExportFfmpeg); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if shift_minus_rect().contains_point(x, y) { return Some(UiTarget::ShiftMinus); }
    if shift_plus_rect().contains_point(x, y) { return Some(UiTarget::ShiftPlus); }
    if aspect_16_9_rect().contains_point(x, y) { return Some(UiTarget::Aspect16x9); }
    if aspect_9_16_rect().contains_point(x, y) { return Some(UiTarget::Aspect9x16); }
    if toggle_box_rect().contains_point(x, y) { return Some(UiTarget::ToggleBox); }
    if toggle_karaoke_rect().contains_point(x, y) { return Some(UiTarget::ToggleKaraoke); }
    if play_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }

    // Left Cue Panel
    if search_input_rect().contains_point(x, y) { return Some(UiTarget::SearchInput); }
    if clear_search_rect().contains_point(x, y) { return Some(UiTarget::ClearSearch); }
    if reload_demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
    if add_cue_rect().contains_point(x, y) { return Some(UiTarget::AddCue); }
    if dup_cue_rect().contains_point(x, y) { return Some(UiTarget::DupCue); }
    if del_cue_rect().contains_point(x, y) { return Some(UiTarget::DelCue); }
    if split_cue_rect().contains_point(x, y) { return Some(UiTarget::SplitCue); }
    if merge_cue_rect().contains_point(x, y) { return Some(UiTarget::MergeCue); }
    if scroll_up_rect().contains_point(x, y) { return Some(UiTarget::ScrollUp); }
    if scroll_down_rect().contains_point(x, y) { return Some(UiTarget::ScrollDown); }
    for r in 0..visible_rows.min(MAX_VISIBLE_CUE_ROWS) {
        if cue_row_rect(r).contains_point(x, y) {
            return Some(UiTarget::CueRow(r));
        }
    }

    // Right Stage & Inspector
    for i in 0..3 {
        if align_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Align(i));
        }
    }
    if STAGE_VIEWPORT_RECT.contains_point(x, y) {
        return Some(UiTarget::StagePreview);
    }
    for i in 0..4 {
        if preset_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }
    if start_minus_rect().contains_point(x, y) { return Some(UiTarget::StartMinus); }
    if start_plus_rect().contains_point(x, y) { return Some(UiTarget::StartPlus); }
    if end_minus_rect().contains_point(x, y) { return Some(UiTarget::EndMinus); }
    if end_plus_rect().contains_point(x, y) { return Some(UiTarget::EndPlus); }
    if cue_text_input_rect().contains_point(x, y) { return Some(UiTarget::CueTextInput); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }

    // Bottom Waveform Timeline
    if seek_start_rect().contains_point(x, y) { return Some(UiTarget::SeekStart); }
    if prev_cue_rect().contains_point(x, y) { return Some(UiTarget::PrevCue); }
    if next_cue_rect().contains_point(x, y) { return Some(UiTarget::NextCue); }
    if seek_end_rect().contains_point(x, y) { return Some(UiTarget::SeekEnd); }
    if zoom_out_rect().contains_point(x, y) { return Some(UiTarget::ZoomOut); }
    if zoom_in_rect().contains_point(x, y) { return Some(UiTarget::ZoomIn); }

    if cue_track_rect().contains_point(x, y) {
        for (idx, cue) in cues.iter().enumerate() {
            if let Some(br) = cue_block_rect(cue, view_start_ms, view_dur_ms) {
                if br.contains_point(x, y) {
                    return Some(UiTarget::TimelineCueBlock(idx));
                }
            }
        }
        return Some(UiTarget::WaveformScrub);
    }
    if ruler_rect().contains_point(x, y) || waveform_rect().contains_point(x, y) {
        return Some(UiTarget::WaveformScrub);
    }

    None
}
