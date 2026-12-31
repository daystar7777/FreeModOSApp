//! Deterministic `880 x 580` layout geometry and hit-testing for GraphLab.
//! Every interactive control and semantic node has a strictly in-bounds, pairwise
//! non-overlapping `Rect` verified by host unit tests.

use gui_core::Rect;

pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;
pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;

pub const APP_CONTROL_RECT: Rect = Rect::new(0, 0, WIN_W, 32);
pub const TOOLBAR_RECT: Rect = Rect::new(0, 32, WIN_W, 66);
pub const SIDEBAR_RECT: Rect = Rect::new(0, 66, 256, 554);
pub const WORKSPACE_RECT: Rect = Rect::new(256, 66, WIN_W, 554);
pub const PLOT_CARD_RECT: Rect = Rect::new(264, 100, 872, 440);
pub const PLOT_INNER_RECT: Rect = Rect::new(266, 102, 870, 438);
pub const CARD_DERIV_RECT: Rect = Rect::new(264, 446, 462, 548);
pub const CARD_INTEGRAL_RECT: Rect = Rect::new(468, 446, 666, 548);
pub const CARD_POINTS_RECT: Rect = Rect::new(672, 446, 872, 548);
pub const STATUS_RECT: Rect = Rect::new(0, 554, WIN_W, WIN_H);

pub const PLOT_W: u32 = 604;
pub const PLOT_H: u32 = 336;

pub const PRESET_COUNT: usize = 4;
pub const EXPR_SLOTS: usize = 4;
pub const PARAM_COUNT: usize = 3;

// --- Top Toolbar (`y = 37..61`, h = 24) ---
pub const fn save_btn_rect() -> Rect { Rect::from_xywh(8, 37, 42, 24) }
pub const fn load_btn_rect() -> Rect { Rect::from_xywh(54, 37, 42, 24) }
pub const fn path_input_rect() -> Rect { Rect::from_xywh(100, 37, 164, 24) }

pub const fn export_svg_rect() -> Rect { Rect::from_xywh(274, 37, 38, 24) }
pub const fn export_png_rect() -> Rect { Rect::from_xywh(316, 37, 38, 24) }
pub const fn export_pdf_rect() -> Rect { Rect::from_xywh(358, 37, 38, 24) }

pub const fn undo_rect() -> Rect { Rect::from_xywh(406, 37, 44, 24) }
pub const fn redo_rect() -> Rect { Rect::from_xywh(454, 37, 44, 24) }

pub const fn mode_cart_rect() -> Rect { Rect::from_xywh(508, 37, 44, 24) }
pub const fn mode_polar_rect() -> Rect { Rect::from_xywh(556, 37, 48, 24) }

pub const fn grid_toggle_rect() -> Rect { Rect::from_xywh(614, 37, 42, 24) }
pub const fn axes_toggle_rect() -> Rect { Rect::from_xywh(660, 37, 44, 24) }
pub const fn tangent_toggle_rect() -> Rect { Rect::from_xywh(708, 37, 40, 24) }
pub const fn integral_toggle_rect() -> Rect { Rect::from_xywh(752, 37, 36, 24) }
pub const fn points_toggle_rect() -> Rect { Rect::from_xywh(792, 37, 36, 24) }
pub const fn reset_view_rect() -> Rect { Rect::from_xywh(832, 37, 42, 24) }

// --- Left Sidebar: Presets (2x2) ---
pub const fn preset_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 122, 86 + row * 26, 118, 22)
}

// --- Left Sidebar: 4 Expression Slots ---
pub const fn expr_row_y(idx: usize) -> i32 {
    158 + (idx as i32) * 44
}
pub const fn expr_vis_rect(idx: usize) -> Rect {
    Rect::from_xywh(8, expr_row_y(idx), 26, 36)
}
pub const fn expr_sel_rect(idx: usize) -> Rect {
    Rect::from_xywh(38, expr_row_y(idx), 24, 36)
}
pub const fn expr_input_rect(idx: usize) -> Rect {
    Rect::from_xywh(66, expr_row_y(idx), 182, 36)
}

// --- Left Sidebar: 3 Parameter Sliders (a, b, c) ---
pub const fn param_row_y(idx: usize) -> i32 {
    354 + (idx as i32) * 34
}
pub const fn param_dec_rect(idx: usize) -> Rect {
    Rect::from_xywh(8, param_row_y(idx), 24, 28)
}
pub const fn param_slider_rect(idx: usize) -> Rect {
    Rect::from_xywh(36, param_row_y(idx), 184, 28)
}
pub const fn param_inc_rect(idx: usize) -> Rect {
    Rect::from_xywh(224, param_row_y(idx), 24, 28)
}

// --- Left Sidebar: Trace x0 & Integral [a, b] Controls ---
pub const fn trace_dec_rect() -> Rect { Rect::from_xywh(8, 480, 28, 26) }
pub const fn trace_slider_rect() -> Rect { Rect::from_xywh(40, 480, 176, 26) }
pub const fn trace_inc_rect() -> Rect { Rect::from_xywh(220, 480, 28, 26) }

pub const fn int_a_dec_rect() -> Rect { Rect::from_xywh(8, 514, 28, 26) }
pub const fn int_a_inc_rect() -> Rect { Rect::from_xywh(40, 514, 28, 26) }
pub const fn int_bounds_rect() -> Rect { Rect::from_xywh(72, 514, 112, 26) }
pub const fn int_b_dec_rect() -> Rect { Rect::from_xywh(188, 514, 28, 26) }
pub const fn int_b_inc_rect() -> Rect { Rect::from_xywh(220, 514, 28, 26) }

// --- Right Workspace: Viewport Navigation Strip (`y = 71..95`) ---
pub const fn pan_left_rect() -> Rect { Rect::from_xywh(524, 71, 30, 24) }
pub const fn pan_right_rect() -> Rect { Rect::from_xywh(558, 71, 30, 24) }
pub const fn pan_up_rect() -> Rect { Rect::from_xywh(592, 71, 30, 24) }
pub const fn pan_down_rect() -> Rect { Rect::from_xywh(626, 71, 30, 24) }
pub const fn zoom_out_rect() -> Rect { Rect::from_xywh(664, 71, 50, 24) }
pub const fn zoom_in_rect() -> Rect { Rect::from_xywh(718, 71, 50, 24) }
pub const fn view_home_rect() -> Rect { Rect::from_xywh(772, 71, 48, 24) }
pub const fn view_fit_rect() -> Rect { Rect::from_xywh(824, 71, 48, 24) }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    SaveProj,
    LoadProj,
    PathInput,
    ExportSvg,
    ExportPng,
    ExportPdf,
    Undo,
    Redo,
    ModeCart,
    ModePolar,
    GridToggle,
    AxesToggle,
    TangentToggle,
    IntegralToggle,
    PointsToggle,
    ResetView,
    Preset(usize),
    ExprVis(usize),
    ExprSel(usize),
    ExprInput(usize),
    ParamDec(usize),
    ParamSlider(usize),
    ParamInc(usize),
    TraceDec,
    TraceSlider,
    TraceInc,
    IntADec,
    IntAInc,
    IntBounds,
    IntBDec,
    IntBInc,
    PanLeft,
    PanRight,
    PanUp,
    PanDown,
    ZoomOut,
    ZoomIn,
    ViewHome,
    ViewFit,
    PlotCanvas,
}

pub fn hit_ui(x: i32, y: i32) -> Option<UiTarget> {
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
    if export_svg_rect().contains_point(x, y) { return Some(UiTarget::ExportSvg); }
    if export_png_rect().contains_point(x, y) { return Some(UiTarget::ExportPng); }
    if export_pdf_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if mode_cart_rect().contains_point(x, y) { return Some(UiTarget::ModeCart); }
    if mode_polar_rect().contains_point(x, y) { return Some(UiTarget::ModePolar); }
    if grid_toggle_rect().contains_point(x, y) { return Some(UiTarget::GridToggle); }
    if axes_toggle_rect().contains_point(x, y) { return Some(UiTarget::AxesToggle); }
    if tangent_toggle_rect().contains_point(x, y) { return Some(UiTarget::TangentToggle); }
    if integral_toggle_rect().contains_point(x, y) { return Some(UiTarget::IntegralToggle); }
    if points_toggle_rect().contains_point(x, y) { return Some(UiTarget::PointsToggle); }
    if reset_view_rect().contains_point(x, y) { return Some(UiTarget::ResetView); }

    for i in 0..PRESET_COUNT {
        if preset_rect(i).contains_point(x, y) { return Some(UiTarget::Preset(i)); }
    }
    for i in 0..EXPR_SLOTS {
        if expr_vis_rect(i).contains_point(x, y) { return Some(UiTarget::ExprVis(i)); }
        if expr_sel_rect(i).contains_point(x, y) { return Some(UiTarget::ExprSel(i)); }
        if expr_input_rect(i).contains_point(x, y) { return Some(UiTarget::ExprInput(i)); }
    }
    for i in 0..PARAM_COUNT {
        if param_dec_rect(i).contains_point(x, y) { return Some(UiTarget::ParamDec(i)); }
        if param_slider_rect(i).contains_point(x, y) { return Some(UiTarget::ParamSlider(i)); }
        if param_inc_rect(i).contains_point(x, y) { return Some(UiTarget::ParamInc(i)); }
    }

    if trace_dec_rect().contains_point(x, y) { return Some(UiTarget::TraceDec); }
    if trace_slider_rect().contains_point(x, y) { return Some(UiTarget::TraceSlider); }
    if trace_inc_rect().contains_point(x, y) { return Some(UiTarget::TraceInc); }
    if int_a_dec_rect().contains_point(x, y) { return Some(UiTarget::IntADec); }
    if int_a_inc_rect().contains_point(x, y) { return Some(UiTarget::IntAInc); }
    if int_bounds_rect().contains_point(x, y) { return Some(UiTarget::IntBounds); }
    if int_b_dec_rect().contains_point(x, y) { return Some(UiTarget::IntBDec); }
    if int_b_inc_rect().contains_point(x, y) { return Some(UiTarget::IntBInc); }

    if pan_left_rect().contains_point(x, y) { return Some(UiTarget::PanLeft); }
    if pan_right_rect().contains_point(x, y) { return Some(UiTarget::PanRight); }
    if pan_up_rect().contains_point(x, y) { return Some(UiTarget::PanUp); }
    if pan_down_rect().contains_point(x, y) { return Some(UiTarget::PanDown); }
    if zoom_out_rect().contains_point(x, y) { return Some(UiTarget::ZoomOut); }
    if zoom_in_rect().contains_point(x, y) { return Some(UiTarget::ZoomIn); }
    if view_home_rect().contains_point(x, y) { return Some(UiTarget::ViewHome); }
    if view_fit_rect().contains_point(x, y) { return Some(UiTarget::ViewFit); }

    if PLOT_CARD_RECT.contains_point(x, y) { return Some(UiTarget::PlotCanvas); }
    None
}
