//! RetroSFX — Deterministic pure-integer `880 x 580` at `(68, 46)` studio layout
//! shared identically by `ui.rs` (rendering + hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::model::{GeneratorKind, ParamId, Waveform};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const BANK_VISIBLE_ROWS: usize = 8;

pub const APP_CTL_RECT: Rect = Rect::from_xywh(0, 0, WIN_W, TITLEBAR_H);
pub const BANK_LIST_RECT: Rect = Rect::from_xywh(8, 276, 192, 228);

pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const LEFT_RAIL_RECT: Rect = Rect::from_xywh(0, 68, 208, 486);
pub const WORKSPACE_RECT: Rect = Rect::from_xywh(208, 68, WIN_W - 208, 486);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const SCOPE_CARD_RECT: Rect = Rect::from_xywh(216, 74, 444, 182);
pub const SCOPE_CANVAS_RECT: Rect = Rect::from_xywh(224, 102, 428, 128);
pub const SPECTRUM_CARD_RECT: Rect = Rect::from_xywh(666, 74, 206, 182);
pub const SPECTRUM_CANVAS_RECT: Rect = Rect::from_xywh(674, 102, 190, 128);
pub const WAVE_BAR_RECT: Rect = Rect::from_xywh(216, 263, 656, 36);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    Audition,
    ExportWav,
    ExportAllWav,
    SaveBank,
    LoadBank,
    Undo,
    Redo,
    BankPathInput,
    ResetBank,

    // Left Rail — Generators
    Generator(usize),

    // Left Rail — Bank
    PatchNew,
    PatchDup,
    PatchDel,
    PatchRow(usize),
    PatchNameInput,

    // Right Workspace — Waveforms
    WaveformBtn(usize),

    // Right Workspace — Parameters
    ParamDec(ParamId),
    ParamSlider(ParamId),
    ParamInc(ParamId),

    // Scope click-to-audition
    ScopeCanvas,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn audition_btn_rect() -> Rect { Rect::from_xywh(8, 37, 94, 26) }
pub fn export_wav_btn_rect() -> Rect { Rect::from_xywh(106, 37, 88, 26) }
pub fn export_all_btn_rect() -> Rect { Rect::from_xywh(198, 37, 84, 26) }
pub fn save_bank_btn_rect() -> Rect { Rect::from_xywh(292, 37, 78, 26) }
pub fn load_bank_btn_rect() -> Rect { Rect::from_xywh(374, 37, 78, 26) }
pub fn undo_btn_rect() -> Rect { Rect::from_xywh(462, 37, 52, 26) }
pub fn redo_btn_rect() -> Rect { Rect::from_xywh(518, 37, 52, 26) }
pub fn bank_path_rect() -> Rect { Rect::from_xywh(580, 37, 224, 26) }
pub fn reset_bank_btn_rect() -> Rect { Rect::from_xywh(808, 37, 64, 26) }

// ============================================================================
// Left Rail (`x = 0..208`, `y = 68..554`)
// ============================================================================

/// 8 procedural generator buttons in a 2×4 grid (`x = 8..200`, `y = 94..214`).
pub fn generator_btn_rect(idx: usize) -> Rect {
    let col = (idx % 2) as i32;
    let row = (idx / 2) as i32;
    Rect::from_xywh(8 + col * 98, 94 + row * 31, 94, 27)
}

pub fn patch_new_rect() -> Rect { Rect::from_xywh(8, 248, 60, 24) }
pub fn patch_dup_rect() -> Rect { Rect::from_xywh(72, 248, 60, 24) }
pub fn patch_del_rect() -> Rect { Rect::from_xywh(136, 248, 64, 24) }

/// Up to 8 visible SFX Bank rows (`y = 278..499`).
pub fn patch_row_rect(row: usize) -> Rect {
    Rect::from_xywh(8, 278 + (row as i32) * 28, 192, 25)
}

pub fn patch_name_rect() -> Rect { Rect::from_xywh(8, 521, 192, 25) }

// ============================================================================
// Waveform Selector Bar (`y = 263..299`, `x = 216..872`)
// ============================================================================

pub fn wave_btn_rect(idx: usize) -> Rect {
    Rect::from_xywh(280 + (idx as i32) * 118, 268, 114, 26)
}

// ============================================================================
// Parameter Deck (3 Group Cards × 4 Parameters = 12 Parameters, `y = 306..548`)
// ============================================================================

pub fn param_card_rect(group: usize) -> Rect {
    let x = match group {
        0 => 216,
        1 => 437,
        _ => 658,
    };
    Rect::from_xywh(x, 306, 214, 242)
}

pub fn param_row_top(param: ParamId) -> i32 {
    336 + (param.row_in_group() as i32) * 52
}

pub fn param_dec_rect(param: ParamId) -> Rect {
    let card = param_card_rect(param.group());
    Rect::from_xywh(card.left + 8, param_row_top(param) + 20, 24, 24)
}

pub fn param_slider_rect(param: ParamId) -> Rect {
    let card = param_card_rect(param.group());
    Rect::from_xywh(card.left + 36, param_row_top(param) + 20, 142, 24)
}

pub fn param_inc_rect(param: ParamId) -> Rect {
    let card = param_card_rect(param.group());
    Rect::from_xywh(card.left + 182, param_row_top(param) + 20, 24, 24)
}

/// Convert pointer `x` inside a parameter slider bar into a quantized parameter value.
pub fn slider_x_to_value(param: ParamId, px: i32) -> i32 {
    let r = param_slider_rect(param);
    let inner_l = r.left + 4;
    let inner_w = (r.width() - 8).max(1);
    let rel = (px - inner_l).clamp(0, inner_w);
    let permille = (rel * 1000) / inner_w;
    param.from_permille(permille)
}

/// Hit-test all interactive UI regions in deterministic front-to-back order.
pub fn hit_ui(x: i32, y: i32, visible_patches: usize) -> Option<UiTarget> {
    // Top toolbar
    if audition_btn_rect().contains_point(x, y) { return Some(UiTarget::Audition); }
    if export_wav_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportWav); }
    if export_all_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportAllWav); }
    if save_bank_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveBank); }
    if load_bank_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadBank); }
    if undo_btn_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_btn_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if bank_path_rect().contains_point(x, y) { return Some(UiTarget::BankPathInput); }
    if reset_bank_btn_rect().contains_point(x, y) { return Some(UiTarget::ResetBank); }

    // 8 Generators
    for i in 0..GeneratorKind::ALL.len() {
        if generator_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::Generator(i));
        }
    }

    // Bank controls & patch rows
    if patch_new_rect().contains_point(x, y) { return Some(UiTarget::PatchNew); }
    if patch_dup_rect().contains_point(x, y) { return Some(UiTarget::PatchDup); }
    if patch_del_rect().contains_point(x, y) { return Some(UiTarget::PatchDel); }
    for row in 0..visible_patches.min(BANK_VISIBLE_ROWS) {
        if patch_row_rect(row).contains_point(x, y) {
            return Some(UiTarget::PatchRow(row));
        }
    }
    if patch_name_rect().contains_point(x, y) { return Some(UiTarget::PatchNameInput); }

    // 5 Waveforms
    for i in 0..Waveform::ALL.len() {
        if wave_btn_rect(i).contains_point(x, y) {
            return Some(UiTarget::WaveformBtn(i));
        }
    }

    // 12 Parameters (`-`, slider, `+`)
    for param in ParamId::ALL {
        if param_dec_rect(param).contains_point(x, y) {
            return Some(UiTarget::ParamDec(param));
        }
        if param_slider_rect(param).contains_point(x, y) {
            return Some(UiTarget::ParamSlider(param));
        }
        if param_inc_rect(param).contains_point(x, y) {
            return Some(UiTarget::ParamInc(param));
        }
    }

    // Oscilloscope click-to-audition
    if SCOPE_CANVAS_RECT.contains_point(x, y) {
        return Some(UiTarget::ScopeCanvas);
    }

    None
}
