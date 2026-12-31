//! StoryBoard Pro — Deterministic pure-integer `880 x 580` at `(68, 46)` director's studio
//! layout shared by `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{
    AspectRatio, BRUSH_SIZES, CANVAS_H, CANVAS_W, CameraMove, SWATCH_COUNT, ShotType, Tool,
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
pub const TOOL_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 112, 344);
pub const VIEWPORT_RECT: Rect = Rect::from_xywh(112, 68, 504, 344);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(616, 68, WIN_W - 616, 344);
pub const TIMELINE_RECT: Rect = Rect::from_xywh(0, 412, WIN_W, 142);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

/// Displayed storyboard canvas rect inside `VIEWPORT_RECT` (`480x270`, exact 5:4 scale of `384x216`).
pub const CANVAS_RECT: Rect = Rect::from_xywh(124, 96, 480, 270);
pub const VIEWPORT_HEADER_RECT: Rect = Rect::from_xywh(120, 72, 488, 20);
pub const VIEWPORT_CAPTION_RECT: Rect = Rect::from_xywh(124, 370, 480, 38);

pub const MAX_VISIBLE_BOARDS: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    NewProj,
    SaveProj,
    LoadProj,
    ExportPdf,
    ExportGif,
    ExportEdl,
    ExportSheet,
    Undo,
    Redo,
    GridToggle,
    OnionToggle,
    Aspect(usize),
    ReloadDemo,
    ClearBoard,
    PlayPause,

    // Left Tool & Ink Rail
    Tool(usize),
    BrushSize(usize),
    Swatch(usize),

    // Right Shot & Directing Inspector
    ShotType(usize),
    CameraMove(usize),
    DurationDec,
    DurationVal,
    DurationInc,
    LoopToggle,
    ActionInput,
    DialogueInput,
    PathInput,

    // Bottom Board Strip Timeline
    PrevBoard,
    NextBoard,
    AddBoard,
    DupBoard,
    MoveBoardLeft,
    MoveBoardRight,
    DelBoard,
    StripScrollLeft,
    StripScrollRight,
    BoardCard(usize),

    // Center Storyboard Canvas
    Canvas,
}

// ============================================================================
// 1. Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn new_btn_rect() -> Rect { Rect::from_xywh(6, 37, 38, 26) }
pub fn save_btn_rect() -> Rect { Rect::from_xywh(47, 37, 42, 26) }
pub fn load_btn_rect() -> Rect { Rect::from_xywh(92, 37, 42, 26) }

pub fn export_pdf_rect() -> Rect { Rect::from_xywh(144, 37, 42, 26) }
pub fn export_gif_rect() -> Rect { Rect::from_xywh(189, 37, 40, 26) }
pub fn export_edl_rect() -> Rect { Rect::from_xywh(232, 37, 40, 26) }
pub fn export_sheet_rect() -> Rect { Rect::from_xywh(275, 37, 48, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(333, 37, 44, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(380, 37, 44, 26) }

pub fn grid_rect() -> Rect { Rect::from_xywh(434, 37, 46, 26) }
pub fn onion_rect() -> Rect { Rect::from_xywh(483, 37, 50, 26) }

pub fn aspect_rect(idx: usize) -> Rect {
    Rect::from_xywh(543 + (idx as i32) * 45, 37, 42, 26)
}

pub fn reload_demo_rect() -> Rect { Rect::from_xywh(685, 37, 48, 26) }
pub fn clear_board_rect() -> Rect { Rect::from_xywh(736, 37, 48, 26) }
pub fn play_rect() -> Rect { Rect::from_xywh(790, 37, 84, 26) }

// ============================================================================
// 2. Left Tool & Ink Rail (`x = 0..112`, `y = 68..412`)
// ============================================================================

pub fn tool_rect(idx: usize) -> Rect {
    Rect::from_xywh(6, 88 + (idx as i32) * 25, 100, 22)
}

pub fn brush_size_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(6, 286, 31, 24),
        1 => Rect::from_xywh(40, 286, 32, 24),
        _ => Rect::from_xywh(75, 286, 31, 24),
    }
}

pub fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 4) as i32;
    let row = (idx / 4) as i32;
    Rect::from_xywh(6 + col * 26, 337 + row * 26, 22, 22)
}

// ============================================================================
// 3. Right Shot & Directing Inspector (`x = 616..880`, `y = 68..412`)
// ============================================================================

pub fn shot_type_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(624, 105, 46, 24),
        1 => Rect::from_xywh(674, 105, 46, 24),
        2 => Rect::from_xywh(724, 105, 46, 24),
        3 => Rect::from_xywh(774, 105, 48, 24),
        _ => Rect::from_xywh(826, 105, 46, 24),
    }
}

pub fn camera_move_rect(idx: usize) -> Rect {
    let col = (idx % 3) as i32;
    let row = (idx / 3) as i32;
    Rect::from_xywh(624 + col * 84, 150 + row * 27, 80, 23)
}

pub fn duration_dec_rect() -> Rect { Rect::from_xywh(624, 223, 52, 24) }
pub fn duration_val_rect() -> Rect { Rect::from_xywh(680, 223, 66, 24) }
pub fn duration_inc_rect() -> Rect { Rect::from_xywh(750, 223, 52, 24) }
pub fn loop_rect() -> Rect { Rect::from_xywh(806, 223, 66, 24) }

pub fn action_input_rect() -> Rect { Rect::from_xywh(624, 268, 248, 38) }
pub fn dialogue_input_rect() -> Rect { Rect::from_xywh(624, 325, 248, 38) }
pub fn path_input_rect() -> Rect { Rect::from_xywh(624, 382, 248, 24) }

// ============================================================================
// 4. Bottom Board Strip Timeline (`x = 0..880`, `y = 412..554`)
// ============================================================================

pub fn prev_board_rect() -> Rect { Rect::from_xywh(8, 417, 48, 24) }
pub fn next_board_rect() -> Rect { Rect::from_xywh(59, 417, 48, 24) }
pub fn add_board_rect() -> Rect { Rect::from_xywh(114, 417, 64, 24) }
pub fn dup_board_rect() -> Rect { Rect::from_xywh(182, 417, 44, 24) }
pub fn move_left_rect() -> Rect { Rect::from_xywh(230, 417, 56, 24) }
pub fn move_right_rect() -> Rect { Rect::from_xywh(290, 417, 56, 24) }
pub fn del_board_rect() -> Rect { Rect::from_xywh(350, 417, 42, 24) }

pub fn strip_scroll_left_rect() -> Rect { Rect::from_xywh(814, 417, 28, 24) }
pub fn strip_scroll_right_rect() -> Rect { Rect::from_xywh(846, 417, 28, 24) }

pub fn board_strip_rect() -> Rect {
    Rect::from_xywh(9, 446, 862, 102)
}

pub fn board_card_rect(slot: usize) -> Rect {
    Rect::from_xywh(9 + (slot as i32) * 145, 446, 137, 102)
}

/// Thumbnail image rect inside `board_card_rect(slot)` (`128x72` exact 16:9).
pub fn board_card_thumb_rect(slot: usize) -> Rect {
    let card = board_card_rect(slot);
    Rect::from_xywh(card.left + 4, card.top + 18, 128, 72)
}

// ============================================================================
// Coordinate Mapping & Hit-Testing (pure integer)
// ============================================================================

/// Map window-local pointer `(x, y)` inside `CANVAS_RECT` to logical `384x216` coords.
pub fn screen_to_canvas(x: i32, y: i32) -> Option<(i16, i16)> {
    if !CANVAS_RECT.contains_point(x, y) {
        return None;
    }
    let lx = ((x - CANVAS_RECT.left) * CANVAS_W as i32) / CANVAS_RECT.width();
    let ly = ((y - CANVAS_RECT.top) * CANVAS_H as i32) / CANVAS_RECT.height();
    Some((
        lx.clamp(0, CANVAS_W as i32 - 1) as i16,
        ly.clamp(0, CANVAS_H as i32 - 1) as i16,
    ))
}

/// Clamp any screen coordinate to the logical `384x216` canvas for smooth drags across borders.
pub fn screen_to_canvas_clamped(x: i32, y: i32) -> (i16, i16) {
    let lx = ((x - CANVAS_RECT.left) * CANVAS_W as i32) / CANVAS_RECT.width();
    let ly = ((y - CANVAS_RECT.top) * CANVAS_H as i32) / CANVAS_RECT.height();
    (
        lx.clamp(0, CANVAS_W as i32 - 1) as i16,
        ly.clamp(0, CANVAS_H as i32 - 1) as i16,
    )
}

/// Hit-test all interactive controls in deterministic priority order.
pub fn hit_ui(x: i32, y: i32, visible_boards: usize) -> Option<UiTarget> {
    // 1. Top Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        if new_btn_rect().contains_point(x, y) { return Some(UiTarget::NewProj); }
        if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
        if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
        if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
        if export_gif_rect().contains_point(x, y) { return Some(UiTarget::ExportGif); }
        if export_edl_rect().contains_point(x, y) { return Some(UiTarget::ExportEdl); }
        if export_sheet_rect().contains_point(x, y) { return Some(UiTarget::ExportSheet); }
        if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
        if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
        if grid_rect().contains_point(x, y) { return Some(UiTarget::GridToggle); }
        if onion_rect().contains_point(x, y) { return Some(UiTarget::OnionToggle); }
        for i in 0..AspectRatio::ALL.len() {
            if aspect_rect(i).contains_point(x, y) {
                return Some(UiTarget::Aspect(i));
            }
        }
        if reload_demo_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }
        if clear_board_rect().contains_point(x, y) { return Some(UiTarget::ClearBoard); }
        if play_rect().contains_point(x, y) { return Some(UiTarget::PlayPause); }
        return None;
    }

    // 2. Left Tool & Ink Rail
    if TOOL_RAIL_RECT.contains_point(x, y) {
        for i in 0..Tool::ALL.len() {
            if tool_rect(i).contains_point(x, y) {
                return Some(UiTarget::Tool(i));
            }
        }
        for i in 0..BRUSH_SIZES.len() {
            if brush_size_rect(i).contains_point(x, y) {
                return Some(UiTarget::BrushSize(i));
            }
        }
        for i in 0..SWATCH_COUNT {
            if swatch_rect(i).contains_point(x, y) {
                return Some(UiTarget::Swatch(i));
            }
        }
        return None;
    }

    // 3. Center Canvas
    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }

    // 4. Right Shot & Directing Inspector
    if INSPECTOR_RECT.contains_point(x, y) {
        for i in 0..ShotType::ALL.len() {
            if shot_type_rect(i).contains_point(x, y) {
                return Some(UiTarget::ShotType(i));
            }
        }
        for i in 0..CameraMove::ALL.len() {
            if camera_move_rect(i).contains_point(x, y) {
                return Some(UiTarget::CameraMove(i));
            }
        }
        if duration_dec_rect().contains_point(x, y) { return Some(UiTarget::DurationDec); }
        if duration_val_rect().contains_point(x, y) { return Some(UiTarget::DurationVal); }
        if duration_inc_rect().contains_point(x, y) { return Some(UiTarget::DurationInc); }
        if loop_rect().contains_point(x, y) { return Some(UiTarget::LoopToggle); }
        if action_input_rect().contains_point(x, y) { return Some(UiTarget::ActionInput); }
        if dialogue_input_rect().contains_point(x, y) { return Some(UiTarget::DialogueInput); }
        if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
        return None;
    }

    // 5. Bottom Board Strip Timeline
    if TIMELINE_RECT.contains_point(x, y) {
        if prev_board_rect().contains_point(x, y) { return Some(UiTarget::PrevBoard); }
        if next_board_rect().contains_point(x, y) { return Some(UiTarget::NextBoard); }
        if add_board_rect().contains_point(x, y) { return Some(UiTarget::AddBoard); }
        if dup_board_rect().contains_point(x, y) { return Some(UiTarget::DupBoard); }
        if move_left_rect().contains_point(x, y) { return Some(UiTarget::MoveBoardLeft); }
        if move_right_rect().contains_point(x, y) { return Some(UiTarget::MoveBoardRight); }
        if del_board_rect().contains_point(x, y) { return Some(UiTarget::DelBoard); }
        if strip_scroll_left_rect().contains_point(x, y) { return Some(UiTarget::StripScrollLeft); }
        if strip_scroll_right_rect().contains_point(x, y) { return Some(UiTarget::StripScrollRight); }
        for slot in 0..visible_boards.min(MAX_VISIBLE_BOARDS) {
            if board_card_rect(slot).contains_point(x, y) {
                return Some(UiTarget::BoardCard(slot));
            }
        }
        return None;
    }

    None
}
