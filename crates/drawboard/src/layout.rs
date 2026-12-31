//! Deterministic UI layout and hit-testing for DrawBoard.
//! Shared between host unit tests and the bare-metal FreeModOS UI renderer.

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_Y: i32 = TITLEBAR_H;
pub const TOOLBAR_H: i32 = 38;
pub const WORK_TOP: i32 = TOOLBAR_Y + TOOLBAR_H; // 70
pub const STATUS_H: i32 = 27;
pub const WORK_BOT: i32 = (WIN_H as i32) - 1 - STATUS_H; // 532

pub const SIDEBAR_W: i32 = 196;
pub const SIDEBAR_RECT: Rect = Rect::new(1, WORK_TOP, 1 + SIDEBAR_W, WORK_BOT);
pub const CANVAS_RECT: Rect = Rect::new(1 + SIDEBAR_W, WORK_TOP, (WIN_W as i32) - 1, WORK_BOT);
pub const TOOLBAR_RECT: Rect = Rect::new(1, TOOLBAR_Y, (WIN_W as i32) - 1, WORK_TOP);
pub const STATUS_RECT: Rect = Rect::new(1, WORK_BOT, (WIN_W as i32) - 1, (WIN_H as i32) - 1);

pub const TOOL_COUNT: usize = 7;
pub const SWATCH_COUNT: usize = 6;
pub const MAX_VISIBLE_LAYERS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    Tool(usize),
    Undo,
    Redo,
    GridToggle,
    SnapToggle,
    CanvasThemeToggle,
    PresetCycle,
    SaveBtn,
    ExportSvgBtn,
    StrokeSwatch(usize),
    FillSwatch(usize),
    WidthBtn(u8),
    StyleBtn(usize),
    LabelInput,
    DupBtn,
    DelBtn,
    FrontBtn,
    BackBtn,
    LayerScrollUp,
    LayerScrollDown,
    ClearBtn,
    ZoomOut,
    ZoomReset,
    ZoomIn,
    LayerRow(usize),
    Canvas,
}

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
}

pub fn layers_list_rect() -> Rect {
    Rect::from_xywh(10, WORK_TOP + 291, 182, (MAX_VISIBLE_LAYERS as i32) * 23 - 2)
}

pub fn tool_rect(idx: usize) -> Rect {
    let x = 6 + (idx as i32) * 40;
    Rect::from_xywh(x, TOOLBAR_Y + 5, 38, 28)
}

pub fn undo_rect() -> Rect {
    Rect::from_xywh(298, TOOLBAR_Y + 5, 48, 28)
}

pub fn redo_rect() -> Rect {
    Rect::from_xywh(350, TOOLBAR_Y + 5, 48, 28)
}

pub fn grid_rect() -> Rect {
    Rect::from_xywh(406, TOOLBAR_Y + 5, 44, 28)
}

pub fn snap_rect() -> Rect {
    Rect::from_xywh(454, TOOLBAR_Y + 5, 44, 28)
}

pub fn theme_rect() -> Rect {
    Rect::from_xywh(506, TOOLBAR_Y + 5, 56, 28)
}

pub fn preset_rect() -> Rect {
    Rect::from_xywh(566, TOOLBAR_Y + 5, 76, 28)
}

pub fn save_rect() -> Rect {
    Rect::from_xywh(650, TOOLBAR_Y + 5, 52, 28)
}

pub fn export_svg_rect() -> Rect {
    Rect::from_xywh(706, TOOLBAR_Y + 5, 104, 28)
}

// Sidebar sections (x: 12..186, width 174)
pub fn stroke_swatch_rect(idx: usize) -> Rect {
    let x = 12 + (idx as i32) * 29;
    Rect::from_xywh(x, WORK_TOP + 26, 24, 24)
}

pub fn fill_swatch_rect(idx: usize) -> Rect {
    let x = 12 + (idx as i32) * 29;
    Rect::from_xywh(x, WORK_TOP + 76, 24, 24)
}

pub fn width_btn_rect(slot: usize) -> Rect {
    let x = 12 + (slot as i32) * 59;
    Rect::from_xywh(x, WORK_TOP + 124, 55, 24)
}

pub fn style_btn_rect(slot: usize) -> Rect {
    let x = 12 + (slot as i32) * 59;
    Rect::from_xywh(x, WORK_TOP + 153, 55, 24)
}

pub fn label_input_rect() -> Rect {
    Rect::from_xywh(12, WORK_TOP + 202, 173, 26)
}

pub fn dup_btn_rect() -> Rect {
    Rect::from_xywh(12, WORK_TOP + 234, 41, 23)
}

pub fn del_btn_rect() -> Rect {
    Rect::from_xywh(56, WORK_TOP + 234, 41, 23)
}

pub fn front_btn_rect() -> Rect {
    Rect::from_xywh(100, WORK_TOP + 234, 41, 23)
}

pub fn back_btn_rect() -> Rect {
    Rect::from_xywh(144, WORK_TOP + 234, 41, 23)
}

pub fn layers_header_rect() -> Rect {
    Rect::from_xywh(12, WORK_TOP + 266, 81, 20)
}

pub fn layer_scroll_up_rect() -> Rect {
    Rect::from_xywh(95, WORK_TOP + 266, 19, 20)
}

pub fn layer_scroll_down_rect() -> Rect {
    Rect::from_xywh(116, WORK_TOP + 266, 19, 20)
}

pub fn clear_btn_rect() -> Rect {
    Rect::from_xywh(138, WORK_TOP + 266, 47, 20)
}

pub fn layer_row_rect(row: usize) -> Rect {
    Rect::from_xywh(10, WORK_TOP + 291 + (row as i32) * 23, 175, 21)
}

pub fn layer_scrollbar_rect() -> Rect {
    Rect::from_xywh(188, WORK_TOP + 291, 4, (MAX_VISIBLE_LAYERS as i32) * 23 - 2)
}

pub fn zoom_out_rect() -> Rect {
    Rect::from_xywh(CANVAS_RECT.right - 92, CANVAS_RECT.bottom - 30, 22, 22)
}

pub fn zoom_label_rect() -> Rect {
    Rect::from_xywh(CANVAS_RECT.right - 68, CANVAS_RECT.bottom - 30, 38, 22)
}

pub fn zoom_in_rect() -> Rect {
    Rect::from_xywh(CANVAS_RECT.right - 28, CANVAS_RECT.bottom - 30, 22, 22)
}

pub fn status_left_rect() -> Rect {
    Rect::new(STATUS_RECT.left + 8, STATUS_RECT.top + 2, STATUS_RECT.right - 290, STATUS_RECT.bottom - 2)
}

pub fn status_right_rect() -> Rect {
    Rect::new(STATUS_RECT.right - 288, STATUS_RECT.top + 2, STATUS_RECT.right - 8, STATUS_RECT.bottom - 2)
}

pub fn hit_ui(x: i32, y: i32, visible_layers: usize) -> Option<UiTarget> {
    // Toolbar
    if TOOLBAR_RECT.contains_point(x, y) {
        for i in 0..TOOL_COUNT {
            if tool_rect(i).contains_point(x, y) {
                return Some(UiTarget::Tool(i));
            }
        }
        if undo_rect().contains_point(x, y) {
            return Some(UiTarget::Undo);
        }
        if redo_rect().contains_point(x, y) {
            return Some(UiTarget::Redo);
        }
        if grid_rect().contains_point(x, y) {
            return Some(UiTarget::GridToggle);
        }
        if snap_rect().contains_point(x, y) {
            return Some(UiTarget::SnapToggle);
        }
        if theme_rect().contains_point(x, y) {
            return Some(UiTarget::CanvasThemeToggle);
        }
        if preset_rect().contains_point(x, y) {
            return Some(UiTarget::PresetCycle);
        }
        if save_rect().contains_point(x, y) {
            return Some(UiTarget::SaveBtn);
        }
        if export_svg_rect().contains_point(x, y) {
            return Some(UiTarget::ExportSvgBtn);
        }
        return None;
    }

    // Sidebar
    if SIDEBAR_RECT.contains_point(x, y) {
        for i in 0..SWATCH_COUNT {
            if stroke_swatch_rect(i).contains_point(x, y) {
                return Some(UiTarget::StrokeSwatch(i));
            }
            if fill_swatch_rect(i).contains_point(x, y) {
                return Some(UiTarget::FillSwatch(i));
            }
        }
        for slot in 0..3 {
            if width_btn_rect(slot).contains_point(x, y) {
                return Some(UiTarget::WidthBtn((slot as u8) + 1));
            }
            if style_btn_rect(slot).contains_point(x, y) {
                return Some(UiTarget::StyleBtn(slot));
            }
        }
        if label_input_rect().contains_point(x, y) {
            return Some(UiTarget::LabelInput);
        }
        if dup_btn_rect().contains_point(x, y) {
            return Some(UiTarget::DupBtn);
        }
        if del_btn_rect().contains_point(x, y) {
            return Some(UiTarget::DelBtn);
        }
        if front_btn_rect().contains_point(x, y) {
            return Some(UiTarget::FrontBtn);
        }
        if back_btn_rect().contains_point(x, y) {
            return Some(UiTarget::BackBtn);
        }
        if layer_scroll_up_rect().contains_point(x, y) {
            return Some(UiTarget::LayerScrollUp);
        }
        if layer_scroll_down_rect().contains_point(x, y) {
            return Some(UiTarget::LayerScrollDown);
        }
        if clear_btn_rect().contains_point(x, y) {
            return Some(UiTarget::ClearBtn);
        }
        let rows = visible_layers.min(MAX_VISIBLE_LAYERS);
        for r in 0..rows {
            if layer_row_rect(r).contains_point(x, y) {
                return Some(UiTarget::LayerRow(r));
            }
        }
        return None;
    }

    // Canvas floating zoom pills take priority over canvas drag
    if zoom_out_rect().contains_point(x, y) {
        return Some(UiTarget::ZoomOut);
    }
    if zoom_label_rect().contains_point(x, y) {
        return Some(UiTarget::ZoomReset);
    }
    if zoom_in_rect().contains_point(x, y) {
        return Some(UiTarget::ZoomIn);
    }
    if CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::Canvas);
    }

    None
}
