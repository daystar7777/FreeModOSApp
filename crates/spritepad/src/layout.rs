//! Deterministic window layout geometry and hit-testing (shared between host tests & target).

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 840;
pub const WIN_H: u32 = 560;
pub const TITLEBAR_H: i32 = 32;

// Root Command/Action Controller rect (in titlebar, zero overlap with controls below)
pub const APP_CONTROL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H);

// Major panel rects
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(8, 36, 824, 32);
pub const LEFT_PANEL_RECT: Rect = Rect::from_xywh(8, 74, 156, 358);
pub const CANVAS_PANEL_RECT: Rect = Rect::from_xywh(172, 74, 440, 358);
pub const PREVIEW_PANEL_RECT: Rect = Rect::from_xywh(620, 74, 212, 130);
pub const PALETTE_PANEL_RECT: Rect = Rect::from_xywh(620, 212, 212, 220);
pub const TIMELINE_PANEL_RECT: Rect = Rect::from_xywh(8, 440, 824, 90);
pub const TIMELINE_FRAMES_RECT: Rect = Rect::from_xywh(144, 447, 678, 76);
pub const STATUS_BAR_RECT: Rect = Rect::from_xywh(8, 534, 824, 22);

// Canvas inner drawing viewport & header strip
pub const CANVAS_HEADER_RECT: Rect = Rect::from_xywh(182, 76, 298, 20);
pub const CANVAS_VIEWPORT: Rect = Rect::from_xywh(182, 98, 420, 326);

// Preview box inside PREVIEW_PANEL_RECT
pub const PREVIEW_BOX: Rect = Rect::from_xywh(630, 102, 80, 80);

// Top toolbar buttons (y = 39, h = 26)
pub const BTN_PRESET_KNIGHT: Rect = Rect::from_xywh(14, 39, 62, 26);
pub const BTN_PRESET_SLIME: Rect = Rect::from_xywh(80, 39, 54, 26);
pub const BTN_PRESET_SHIP: Rect = Rect::from_xywh(138, 39, 48, 26);

pub const BTN_SIZE_16: Rect = Rect::from_xywh(200, 39, 54, 26);
pub const BTN_SIZE_24: Rect = Rect::from_xywh(258, 39, 54, 26);

pub const BTN_UNDO: Rect = Rect::from_xywh(326, 39, 50, 26);
pub const BTN_REDO: Rect = Rect::from_xywh(380, 39, 50, 26);
pub const BTN_FLIP: Rect = Rect::from_xywh(434, 39, 44, 26);
pub const BTN_CLEAR: Rect = Rect::from_xywh(482, 39, 52, 26);

pub const BTN_SAVE: Rect = Rect::from_xywh(548, 39, 54, 26);
pub const BTN_LOAD: Rect = Rect::from_xywh(606, 39, 54, 26);
pub const BTN_EXP_BMP: Rect = Rect::from_xywh(664, 39, 76, 26);
pub const BTN_EXP_PPM: Rect = Rect::from_xywh(744, 39, 76, 26);

// Left panel options & zoom
pub const BTN_OPT_MIRROR: Rect = Rect::from_xywh(16, 306, 140, 26);
pub const BTN_OPT_ONION: Rect = Rect::from_xywh(16, 337, 140, 26);
pub const BTN_OPT_GRID: Rect = Rect::from_xywh(16, 368, 140, 26);
pub const BTN_ZOOM_OUT: Rect = Rect::from_xywh(16, 399, 30, 26);
pub const ZOOM_READOUT_RECT: Rect = Rect::from_xywh(48, 399, 76, 26);
pub const BTN_ZOOM_IN: Rect = Rect::from_xywh(126, 399, 30, 26);

// Right preview panel controls
pub const BTN_PLAY: Rect = Rect::from_xywh(718, 102, 106, 26);
pub const BTN_FPS_DOWN: Rect = Rect::from_xywh(718, 134, 24, 24);
pub const FPS_READOUT_RECT: Rect = Rect::from_xywh(744, 134, 54, 24);
pub const BTN_FPS_UP: Rect = Rect::from_xywh(800, 134, 24, 24);
pub const BTN_PREV_FRAME: Rect = Rect::from_xywh(718, 162, 51, 22);
pub const BTN_NEXT_FRAME: Rect = Rect::from_xywh(773, 162, 51, 22);

// Right palette panel controls
pub const SWATCH_FG_RECT: Rect = Rect::from_xywh(630, 238, 28, 28);
pub const SWATCH_BG_RECT: Rect = Rect::from_xywh(664, 242, 22, 22);
pub const BTN_SWAP_COLORS: Rect = Rect::from_xywh(694, 240, 46, 24);
pub const HEX_INPUT_RECT: Rect = Rect::from_xywh(744, 240, 80, 24);

// Timeline panel left controls
pub const BTN_FRAME_ADD: Rect = Rect::from_xywh(16, 466, 56, 24);
pub const BTN_FRAME_DUP: Rect = Rect::from_xywh(76, 466, 56, 24);
pub const BTN_FRAME_DEL: Rect = Rect::from_xywh(16, 496, 48, 24);
pub const BTN_FRAME_LEFT: Rect = Rect::from_xywh(68, 496, 30, 24);
pub const BTN_FRAME_RIGHT: Rect = Rect::from_xywh(102, 496, 30, 24);

pub const MAX_FRAMES: usize = 8;

/// Tool button rectangle for tool index 0..6.
pub const fn tool_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(16, 98 + (idx as i32) * 30, 140, 26)
}

/// Palette swatch rectangle for index 0..24 (6 cols x 4 rows).
pub const fn swatch_rect(idx: usize) -> Rect {
    let col = (idx % 6) as i32;
    let row = (idx / 6) as i32;
    Rect::from_xywh(630 + col * 32, 274 + row * 30, 28, 26)
}

/// Palette selector tab rectangle for index 0..3.
pub const fn palette_tab_rect(idx: usize) -> Rect {
    Rect::from_xywh(630 + (idx as i32) * 64, 398, 60, 24)
}

/// Timeline frame card rectangle for frame slot 0..8.
pub const fn frame_card_rect(idx: usize) -> Rect {
    Rect::from_xywh(144 + (idx as i32) * 84, 447, 78, 76)
}

/// Computes the centered pixel-art canvas rectangle inside `CANVAS_VIEWPORT`.
pub fn canvas_rect(canvas_w: usize, canvas_h: usize, cell_px: i32) -> Rect {
    let px_w = (canvas_w as i32) * cell_px;
    let px_h = (canvas_h as i32) * cell_px;
    let x = CANVAS_VIEWPORT.left + (CANVAS_VIEWPORT.width() - px_w) / 2;
    let y = CANVAS_VIEWPORT.top + (CANVAS_VIEWPORT.height() - px_h) / 2;
    Rect::from_xywh(x, y, px_w, px_h)
}

/// Maps window-local `(x, y)` to a canvas pixel `(cx, cy)` if inside the canvas.
pub fn point_to_cell(
    x: i32,
    y: i32,
    canvas_w: usize,
    canvas_h: usize,
    cell_px: i32,
) -> Option<(usize, usize)> {
    if cell_px <= 0 {
        return None;
    }
    let r = canvas_rect(canvas_w, canvas_h, cell_px);
    if !r.contains_point(x, y) {
        return None;
    }
    let cx = ((x - r.left) / cell_px) as usize;
    let cy = ((y - r.top) / cell_px) as usize;
    if cx < canvas_w && cy < canvas_h {
        Some((cx, cy))
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitTarget {
    Preset(usize),
    Size16,
    Size24,
    Undo,
    Redo,
    Flip,
    Clear,
    Save,
    Load,
    ExportBmp,
    ExportPpm,
    Tool(usize),
    Mirror,
    Onion,
    Grid,
    ZoomOut,
    ZoomIn,
    PlayToggle,
    FpsDown,
    FpsUp,
    PrevFrame,
    NextFrame,
    SwatchFg,
    SwatchBg,
    SwapColors,
    HexInput,
    Swatch(usize),
    PaletteTab(usize),
    FrameAdd,
    FrameDup,
    FrameDel,
    FrameMoveLeft,
    FrameMoveRight,
    FrameCard(usize),
    EmptyFrameSlot(usize),
    Canvas(usize, usize),
}

/// Deterministic hit-test across all interactive UI elements.
pub fn hit_test(
    x: i32,
    y: i32,
    canvas_w: usize,
    canvas_h: usize,
    cell_px: i32,
    frame_count: usize,
) -> Option<HitTarget> {
    if let Some((cx, cy)) = point_to_cell(x, y, canvas_w, canvas_h, cell_px) {
        return Some(HitTarget::Canvas(cx, cy));
    }

    // Toolbar
    if BTN_PRESET_KNIGHT.contains_point(x, y) { return Some(HitTarget::Preset(0)); }
    if BTN_PRESET_SLIME.contains_point(x, y) { return Some(HitTarget::Preset(1)); }
    if BTN_PRESET_SHIP.contains_point(x, y) { return Some(HitTarget::Preset(2)); }
    if BTN_SIZE_16.contains_point(x, y) { return Some(HitTarget::Size16); }
    if BTN_SIZE_24.contains_point(x, y) { return Some(HitTarget::Size24); }
    if BTN_UNDO.contains_point(x, y) { return Some(HitTarget::Undo); }
    if BTN_REDO.contains_point(x, y) { return Some(HitTarget::Redo); }
    if BTN_FLIP.contains_point(x, y) { return Some(HitTarget::Flip); }
    if BTN_CLEAR.contains_point(x, y) { return Some(HitTarget::Clear); }
    if BTN_SAVE.contains_point(x, y) { return Some(HitTarget::Save); }
    if BTN_LOAD.contains_point(x, y) { return Some(HitTarget::Load); }
    if BTN_EXP_BMP.contains_point(x, y) { return Some(HitTarget::ExportBmp); }
    if BTN_EXP_PPM.contains_point(x, y) { return Some(HitTarget::ExportPpm); }

    // Left panel
    for i in 0..6 {
        if tool_btn_rect(i).contains_point(x, y) {
            return Some(HitTarget::Tool(i));
        }
    }
    if BTN_OPT_MIRROR.contains_point(x, y) { return Some(HitTarget::Mirror); }
    if BTN_OPT_ONION.contains_point(x, y) { return Some(HitTarget::Onion); }
    if BTN_OPT_GRID.contains_point(x, y) { return Some(HitTarget::Grid); }
    if BTN_ZOOM_OUT.contains_point(x, y) { return Some(HitTarget::ZoomOut); }
    if BTN_ZOOM_IN.contains_point(x, y) { return Some(HitTarget::ZoomIn); }

    // Right preview panel
    if BTN_PLAY.contains_point(x, y) { return Some(HitTarget::PlayToggle); }
    if BTN_FPS_DOWN.contains_point(x, y) { return Some(HitTarget::FpsDown); }
    if BTN_FPS_UP.contains_point(x, y) { return Some(HitTarget::FpsUp); }
    if BTN_PREV_FRAME.contains_point(x, y) { return Some(HitTarget::PrevFrame); }
    if BTN_NEXT_FRAME.contains_point(x, y) { return Some(HitTarget::NextFrame); }

    // Right palette panel
    if SWATCH_FG_RECT.contains_point(x, y) { return Some(HitTarget::SwatchFg); }
    if SWATCH_BG_RECT.contains_point(x, y) { return Some(HitTarget::SwatchBg); }
    if BTN_SWAP_COLORS.contains_point(x, y) { return Some(HitTarget::SwapColors); }
    if HEX_INPUT_RECT.contains_point(x, y) { return Some(HitTarget::HexInput); }
    for i in 0..24 {
        if swatch_rect(i).contains_point(x, y) {
            return Some(HitTarget::Swatch(i));
        }
    }
    for i in 0..3 {
        if palette_tab_rect(i).contains_point(x, y) {
            return Some(HitTarget::PaletteTab(i));
        }
    }

    // Timeline controls & frame cards
    if BTN_FRAME_ADD.contains_point(x, y) { return Some(HitTarget::FrameAdd); }
    if BTN_FRAME_DUP.contains_point(x, y) { return Some(HitTarget::FrameDup); }
    if BTN_FRAME_DEL.contains_point(x, y) { return Some(HitTarget::FrameDel); }
    if BTN_FRAME_LEFT.contains_point(x, y) { return Some(HitTarget::FrameMoveLeft); }
    if BTN_FRAME_RIGHT.contains_point(x, y) { return Some(HitTarget::FrameMoveRight); }

    let visible_frames = frame_count.min(MAX_FRAMES);
    for i in 0..visible_frames {
        if frame_card_rect(i).contains_point(x, y) {
            return Some(HitTarget::FrameCard(i));
        }
    }
    for i in visible_frames..MAX_FRAMES {
        if frame_card_rect(i).contains_point(x, y) {
            return Some(HitTarget::EmptyFrameSlot(i));
        }
    }

    None
}
