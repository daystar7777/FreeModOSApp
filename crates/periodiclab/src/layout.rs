//! PeriodicLab — Deterministic Pure-Integer `880 x 580` at `(68, 46)` Layout
//! shared by both `ui.rs` (rendering + pointer hit-testing) and `semantic.rs`.

use gui_core::Rect;

use crate::elements::{Category, ColorMode, Element, ELEMENTS, QUICK_ELEMENT_ZS};
use crate::engine::{MAX_TEMP_K, MIN_TEMP_K, TEMP_PRESETS};
use crate::formula::SAMPLE_FORMULAS;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
/// Reserved root `NID_APP_CTL` (`id=1`) rect in the titlebar band (strictly in-bounds,
/// zero overlap with window buttons and toolbar).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, 780, 24);
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const FILTER_BAR_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, 28);
pub const TABLE_RECT: Rect = Rect::from_xywh(6, 98, 616, 310);
pub const CALC_RECT: Rect = Rect::from_xywh(6, 412, 616, 140);
pub const BOHR_RECT: Rect = Rect::from_xywh(626, 98, 248, 200);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(626, 302, 248, 250);
pub const INSPECTOR_BODY_RECT: Rect = Rect::from_xywh(626, 302, 248, 208);
pub const QUIZ_PROMPT_RECT: Rect = Rect::from_xywh(626, 302, 248, 52);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 24, WIN_W, 24);

/// Non-interactive hero mini-card tucked cleanly into the d-block gap of the Periodic Table.
pub const TABLE_HERO_RECT: Rect = Rect::from_xywh(124, 117, 292, 87);

/// Periodic Table grid constants (18 cols x 7 periods + gap + 2 f-block rows).
pub const GRID_X: i32 = 24;
pub const GRID_Y: i32 = 116;
pub const CELL_W: i32 = 31;
pub const CELL_H: i32 = 29;
pub const STEP_X: i32 = 33;
pub const STEP_Y: i32 = 31;
pub const FBLOCK_Y: i32 = 341;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    SearchInput,
    PrevElem,
    NextElem,
    ColorModeBtn(usize),
    TempDown,
    TempSlider,
    TempUp,
    QuizToggle,
    OrbitToggle,
    ExportCsv,
    ExportMd,
    ExportPdf,

    // Filter & Temp Preset Strip
    CatAll,
    CatFilter(usize),
    TempPreset(usize),

    // Periodic Table Element Tile
    ElementTile(u8),

    // Stoichiometry Calculator & Quick Elements
    FormulaInput,
    FormulaPreset(usize),
    FormulaClear,
    QuickElement(usize),

    // Right Pane Bottom Actions
    AddToFormula,
    StartQuiz,
    QuizOption(usize),
    QuizNext,
    QuizExit,
}

// ============================================================================
// Top Toolbar (`y = 37..63`, `h = 26`, strictly inside `0..880`)
// ============================================================================

pub fn search_input_rect() -> Rect { Rect::from_xywh(8, 37, 146, 26) }
pub fn prev_elem_rect() -> Rect { Rect::from_xywh(158, 37, 26, 26) }
pub fn next_elem_rect() -> Rect { Rect::from_xywh(187, 37, 26, 26) }

pub fn color_mode_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(221, 37, 58, 26),
        1 => Rect::from_xywh(282, 37, 54, 26),
        2 => Rect::from_xywh(339, 37, 58, 26),
        _ => Rect::from_xywh(400, 37, 62, 26),
    }
}

pub fn temp_down_rect() -> Rect { Rect::from_xywh(474, 37, 22, 26) }
pub fn temp_slider_rect() -> Rect { Rect::from_xywh(499, 37, 104, 26) }
pub fn temp_up_rect() -> Rect { Rect::from_xywh(606, 37, 22, 26) }

pub fn quiz_toggle_rect() -> Rect { Rect::from_xywh(640, 37, 52, 26) }
pub fn orbit_toggle_rect() -> Rect { Rect::from_xywh(695, 37, 50, 26) }
pub fn export_csv_rect() -> Rect { Rect::from_xywh(752, 37, 39, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(794, 37, 36, 26) }
pub fn export_pdf_rect() -> Rect { Rect::from_xywh(833, 37, 39, 26) }

// ============================================================================
// Category Filter & Quick Temperature Strip (`y = 71..93`, `h = 22`)
// ============================================================================

const CAT_SPECS: [(i32, i32); 11] = [
    (8, 32),   // All
    (43, 50),  // Alkali
    (96, 48),  // Alk.E
    (147, 50), // Trans
    (200, 54), // Post-M
    (257, 52), // Metld
    (312, 56), // Nonmt
    (371, 52), // Halog
    (426, 50), // Noble
    (479, 50), // Lanth
    (532, 48), // Actin
];

pub fn cat_all_rect() -> Rect {
    let (x, w) = CAT_SPECS[0];
    Rect::from_xywh(x, 71, w, 22)
}

pub fn cat_filter_rect(idx: usize) -> Rect {
    let (x, w) = CAT_SPECS[(idx + 1).min(10)];
    Rect::from_xywh(x, 71, w, 22)
}

const TEMP_PRESET_SPECS: [(i32, i32); 4] = [
    (588, 40), // 77K
    (631, 46), // 298K
    (680, 52), // 1000K
    (735, 52), // 3000K
];

pub fn temp_preset_rect(idx: usize) -> Rect {
    let (x, w) = TEMP_PRESET_SPECS[idx.min(3)];
    Rect::from_xywh(x, 71, w, 22)
}

pub fn phase_badge_rect() -> Rect {
    Rect::from_xywh(792, 71, 82, 22)
}

// ============================================================================
// Periodic Table Element Tiles (strictly inside `TABLE_RECT`)
// ============================================================================

pub fn grid_cell_rect(row: u8, col: u8) -> Rect {
    let x = GRID_X + col as i32 * STEP_X;
    let y = if row < 7 {
        GRID_Y + row as i32 * STEP_Y
    } else {
        FBLOCK_Y + (row as i32 - 7) * STEP_Y
    };
    Rect::from_xywh(x, y, CELL_W, CELL_H)
}

pub fn element_cell_rect(el: &Element) -> Rect {
    let (row, col) = el.grid_pos();
    grid_cell_rect(row, col)
}

pub fn hit_element_cell(px: i32, py: i32) -> Option<u8> {
    if !TABLE_RECT.contains_point(px, py) {
        return None;
    }
    for el in &ELEMENTS {
        if element_cell_rect(el).contains_point(px, py) {
            return Some(el.z);
        }
    }
    None
}

// ============================================================================
// Stoichiometry Molar Mass & Quick Elements Card (`y = 412..552`)
// ============================================================================

pub fn formula_input_rect() -> Rect { Rect::from_xywh(106, 419, 160, 24) }
pub fn calc_summary_rect() -> Rect { Rect::from_xywh(274, 419, 338, 24) }

const FORMULA_PRESET_SPECS: [(i32, i32); 8] = [
    (14, 72),  // C6H12O6
    (89, 44),  // H2O
    (136, 58), // H2SO4
    (197, 72), // Ca(OH)2
    (272, 82), // Al2(SO4)3
    (357, 58), // Fe2O3
    (418, 48), // NaCl
    (469, 80), // CH3COOH
];

pub fn formula_preset_rect(idx: usize) -> Rect {
    let (x, w) = FORMULA_PRESET_SPECS[idx.min(7)];
    Rect::from_xywh(x, 448, w, 22)
}

pub fn formula_clear_rect() -> Rect { Rect::from_xywh(555, 448, 58, 22) }
pub fn comp_bar_rect() -> Rect { Rect::from_xywh(14, 476, 598, 16) }
pub fn comp_detail_rect() -> Rect { Rect::from_xywh(14, 496, 598, 22) }

pub fn quick_elem_rect(idx: usize) -> Rect {
    let i = idx.min(QUICK_ELEMENT_ZS.len() - 1) as i32;
    Rect::from_xywh(62 + i * 55, 524, 52, 22)
}

// ============================================================================
// Right Pane Inspector & Quiz Controls (`x = 626..874`, `y = 302..552`)
// ============================================================================

pub fn add_to_formula_rect() -> Rect { Rect::from_xywh(634, 516, 116, 28) }
pub fn start_quiz_rect() -> Rect { Rect::from_xywh(756, 516, 110, 28) }

pub fn quiz_option_rect(idx: usize) -> Rect {
    let i = idx.min(3) as i32;
    Rect::from_xywh(634, 360 + i * 34, 232, 30)
}

pub fn quiz_next_rect() -> Rect { Rect::from_xywh(634, 516, 116, 28) }
pub fn quiz_exit_rect() -> Rect { Rect::from_xywh(756, 516, 110, 28) }

/// Map a pointer X inside `temp_slider_rect()` linearly to `0..=4000 K` (pure integer).
pub fn temp_from_slider_x(px: i32) -> i32 {
    let r = temp_slider_rect();
    let pad = 6;
    let usable = (r.width() - pad * 2).max(1);
    let rel = (px - (r.left + pad)).clamp(0, usable);
    let t = MIN_TEMP_K + (rel * (MAX_TEMP_K - MIN_TEMP_K) + usable / 2) / usable;
    // Snap to 10 K increments except at extremes for clean readings
    if t <= 10 {
        0
    } else if t >= MAX_TEMP_K - 10 {
        MAX_TEMP_K
    } else {
        ((t + 5) / 10) * 10
    }
}

/// Complete pointer hit-tester shared between `ui.rs` and host unit tests.
pub fn hit_ui(px: i32, py: i32, quiz_active: bool) -> Option<UiTarget> {
    if search_input_rect().contains_point(px, py) { return Some(UiTarget::SearchInput); }
    if prev_elem_rect().contains_point(px, py) { return Some(UiTarget::PrevElem); }
    if next_elem_rect().contains_point(px, py) { return Some(UiTarget::NextElem); }
    for i in 0..ColorMode::ALL.len() {
        if color_mode_rect(i).contains_point(px, py) {
            return Some(UiTarget::ColorModeBtn(i));
        }
    }
    if temp_down_rect().contains_point(px, py) { return Some(UiTarget::TempDown); }
    if temp_slider_rect().contains_point(px, py) { return Some(UiTarget::TempSlider); }
    if temp_up_rect().contains_point(px, py) { return Some(UiTarget::TempUp); }
    if quiz_toggle_rect().contains_point(px, py) { return Some(UiTarget::QuizToggle); }
    if orbit_toggle_rect().contains_point(px, py) { return Some(UiTarget::OrbitToggle); }
    if export_csv_rect().contains_point(px, py) { return Some(UiTarget::ExportCsv); }
    if export_md_rect().contains_point(px, py) { return Some(UiTarget::ExportMd); }
    if export_pdf_rect().contains_point(px, py) { return Some(UiTarget::ExportPdf); }

    if cat_all_rect().contains_point(px, py) { return Some(UiTarget::CatAll); }
    for i in 0..Category::ALL.len() {
        if cat_filter_rect(i).contains_point(px, py) {
            return Some(UiTarget::CatFilter(i));
        }
    }
    for i in 0..TEMP_PRESETS.len() {
        if temp_preset_rect(i).contains_point(px, py) {
            return Some(UiTarget::TempPreset(i));
        }
    }

    if let Some(z) = hit_element_cell(px, py) {
        return Some(UiTarget::ElementTile(z));
    }

    if formula_input_rect().contains_point(px, py) { return Some(UiTarget::FormulaInput); }
    for i in 0..SAMPLE_FORMULAS.len() {
        if formula_preset_rect(i).contains_point(px, py) {
            return Some(UiTarget::FormulaPreset(i));
        }
    }
    if formula_clear_rect().contains_point(px, py) { return Some(UiTarget::FormulaClear); }
    for i in 0..QUICK_ELEMENT_ZS.len() {
        if quick_elem_rect(i).contains_point(px, py) {
            return Some(UiTarget::QuickElement(i));
        }
    }

    if quiz_active {
        for i in 0..4 {
            if quiz_option_rect(i).contains_point(px, py) {
                return Some(UiTarget::QuizOption(i));
            }
        }
        if quiz_next_rect().contains_point(px, py) { return Some(UiTarget::QuizNext); }
        if quiz_exit_rect().contains_point(px, py) { return Some(UiTarget::QuizExit); }
    } else {
        if add_to_formula_rect().contains_point(px, py) { return Some(UiTarget::AddToFormula); }
        if start_quiz_rect().contains_point(px, py) { return Some(UiTarget::StartQuiz); }
    }

    None
}
