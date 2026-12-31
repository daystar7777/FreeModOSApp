//! RegexLab — Deterministic pure-integer `880 x 580` at `(68, 46)` layout
//! shared by `ui.rs` (rendering + hit-testing) and `semantic.rs` (OS-native semantic UI).
//!
//! Every semantic rectangle is strictly inside `0..880 x 32..580` and pairwise disjoint
//! across all 4 inspector tabs.

use gui_core::Rect;

use crate::model::InspectorTab;
use crate::presets::PRESET_COUNT;

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;

pub const TITLEBAR_H: i32 = 32;
pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const PRESET_BAR_RECT: Rect = Rect::from_xywh(0, 68, WIN_W, 30);
pub const PATTERN_BAR_RECT: Rect = Rect::from_xywh(0, 98, WIN_W, 36);
pub const LEFT_PANE_RECT: Rect = Rect::from_xywh(0, 134, 511, 420);
pub const RIGHT_PANE_RECT: Rect = Rect::from_xywh(511, 134, WIN_W - 511, 420);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, WIN_H - 26, WIN_W, 26);

pub const VISIBLE_TEXT_LINES: usize = 9;
pub const VISIBLE_REPLACE_LINES: usize = 6;
pub const VISIBLE_MATCH_CHIPS: usize = 6;
pub const VISIBLE_GROUP_ROWS: usize = 5;
pub const VISIBLE_EXPLAIN_ROWS: usize = 10;
pub const VISIBLE_TEST_CARDS: usize = 4;
pub const CHEAT_CARD_COUNT: usize = 12;
pub const QUICK_CHIP_COUNT: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Row 1: Top Toolbar
    PathInput,
    SaveProj,
    LoadProj,
    ExportCsv,
    ExportMd,
    Undo,
    Redo,
    PrevMatch,
    NextMatch,
    RedosDemo,
    ResetPreset,
    ClearAll,

    // Row 2: Preset Strip
    Preset(usize), // 0..6

    // Row 3: Pattern & Flags
    PatternInput,
    Flag(usize), // 0=g, 1=i, 2=m, 3=s

    // Left Workbench
    TextScrollUp,
    TextScrollDn,
    TestTextEditor,
    ReplaceInput,
    ApplyReplace,

    // Right Inspector Tabs
    Tab(usize), // 0..4

    // Tab 0: Groups
    MatchChip(usize), // 0..6
    GroupRow(usize),  // 0..6
    QuickChip(usize), // 0..6

    // Tab 1: Explain
    ExplainUp,
    ExplainDn,
    ExplainRow(usize), // 0..10

    // Tab 2: Tests
    RunTests,
    ResetTests,
    TestExpect(usize), // 0..4
    TestLoad(usize),   // 0..4
    TestInput(usize),  // 0..4

    // Tab 3: Cheat Sheet
    CheatCard(usize), // 0..12
}

// ============================================================================
// Root App Command Controller (`NID_APP_CTL = 1`) in titlebar band
// ============================================================================

pub fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 800, 24) }

// ============================================================================
// Row 1: Top Action Toolbar (`y = 37..63`, `h = 26`)
// ============================================================================

pub fn path_input_rect() -> Rect { Rect::from_xywh(8, 37, 178, 26) }
pub fn save_rect() -> Rect { Rect::from_xywh(190, 37, 48, 26) }
pub fn load_rect() -> Rect { Rect::from_xywh(242, 37, 48, 26) }

pub fn export_csv_rect() -> Rect { Rect::from_xywh(302, 37, 46, 26) }
pub fn export_md_rect() -> Rect { Rect::from_xywh(352, 37, 74, 26) }

pub fn undo_rect() -> Rect { Rect::from_xywh(438, 37, 48, 26) }
pub fn redo_rect() -> Rect { Rect::from_xywh(490, 37, 48, 26) }

pub fn prev_match_rect() -> Rect { Rect::from_xywh(550, 37, 52, 26) }
pub fn next_match_rect() -> Rect { Rect::from_xywh(606, 37, 52, 26) }
pub fn redos_demo_rect() -> Rect { Rect::from_xywh(666, 37, 84, 26) }
pub fn reset_rect() -> Rect { Rect::from_xywh(754, 37, 54, 26) }
pub fn clear_rect() -> Rect { Rect::from_xywh(812, 37, 60, 26) }

// ============================================================================
// Row 2: Curated Preset Strip & Telemetry (`y = 71..95`, `h = 24`)
// ============================================================================

pub fn preset_list_rect() -> Rect { Rect::from_xywh(8, 71, 52, 24) }

pub fn preset_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(64, 71, 96, 24),
        1 => Rect::from_xywh(164, 71, 68, 24),
        2 => Rect::from_xywh(236, 71, 80, 24),
        3 => Rect::from_xywh(320, 71, 82, 24),
        4 => Rect::from_xywh(406, 71, 76, 24),
        _ => Rect::from_xywh(486, 71, 82, 24),
    }
}

pub fn stat_matches_rect() -> Rect { Rect::from_xywh(580, 71, 94, 24) }
pub fn stat_steps_rect() -> Rect { Rect::from_xywh(678, 71, 108, 24) }
pub fn stat_tests_rect() -> Rect { Rect::from_xywh(790, 71, 82, 24) }

// ============================================================================
// Row 3: Pattern Editor & Flag Checkboxes (`y = 103..129`, `h = 26`)
// ============================================================================

pub fn pattern_input_rect() -> Rect { Rect::from_xywh(22, 103, 654, 26) }

pub fn flag_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(694, 103, 42, 26),
        1 => Rect::from_xywh(740, 103, 42, 26),
        2 => Rect::from_xywh(786, 103, 42, 26),
        _ => Rect::from_xywh(832, 103, 40, 26),
    }
}

// ============================================================================
// Left Workbench (`x = 8..504`, `y = 136..548`)
// ============================================================================

pub fn text_scroll_up_rect() -> Rect { Rect::from_xywh(398, 137, 50, 20) }
pub fn text_scroll_dn_rect() -> Rect { Rect::from_xywh(452, 137, 52, 20) }
pub fn test_text_rect() -> Rect { Rect::from_xywh(8, 160, 496, 198) }

pub fn replace_input_rect() -> Rect { Rect::from_xywh(68, 368, 376, 26) }
pub fn apply_replace_rect() -> Rect { Rect::from_xywh(448, 368, 56, 26) }
pub fn replace_preview_rect() -> Rect { Rect::from_xywh(8, 398, 496, 150) }

// ============================================================================
// Right Inspector (`x = 518..872`, `y = 137..548`)
// ============================================================================

pub fn tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(518, 137, 86, 24),
        1 => Rect::from_xywh(608, 137, 86, 24),
        2 => Rect::from_xywh(698, 137, 84, 24),
        _ => Rect::from_xywh(786, 137, 86, 24),
    }
}

// Tab 0: Groups + Live AST Summary + Quick Chips
pub fn match_chip_rect(i: usize) -> Rect {
    Rect::from_xywh(518 + (i as i32) * 59, 168, 56, 22)
}

pub fn group_row_rect(i: usize) -> Rect {
    Rect::from_xywh(518, 196 + (i as i32) * 28, 354, 25)
}

pub fn explain_summary_rect() -> Rect {
    Rect::from_xywh(518, 340, 354, 174)
}

pub fn quick_chip_rect(i: usize) -> Rect {
    Rect::from_xywh(518 + (i as i32) * 59, 520, 56, 24)
}

// Tab 1: Full AST Explanation
pub fn explain_list_rect() -> Rect { Rect::from_xywh(518, 168, 246, 20) }
pub fn explain_up_rect() -> Rect { Rect::from_xywh(768, 168, 50, 20) }
pub fn explain_dn_rect() -> Rect { Rect::from_xywh(822, 168, 50, 20) }

pub fn explain_row_rect(i: usize) -> Rect {
    Rect::from_xywh(518, 194 + (i as i32) * 32, 354, 29)
}

// Tab 2: Unit Test Assertions
pub fn run_tests_rect() -> Rect { Rect::from_xywh(518, 168, 118, 24) }
pub fn reset_tests_rect() -> Rect { Rect::from_xywh(640, 168, 128, 24) }
pub fn tests_summary_rect() -> Rect { Rect::from_xywh(772, 168, 100, 24) }

pub fn test_card_rect(i: usize) -> Rect {
    Rect::from_xywh(518, 200 + (i as i32) * 86, 354, 78)
}

pub fn test_expect_rect(i: usize) -> Rect {
    let cy = 200 + (i as i32) * 86;
    Rect::from_xywh(584, cy + 6, 144, 24)
}

pub fn test_load_rect(i: usize) -> Rect {
    let cy = 200 + (i as i32) * 86;
    Rect::from_xywh(734, cy + 6, 132, 24)
}

pub fn test_input_rect(i: usize) -> Rect {
    let cy = 200 + (i as i32) * 86;
    Rect::from_xywh(524, cy + 38, 342, 28)
}

// Tab 3: Interactive Cheat Sheet (2 cols x 6 rows)
pub fn cheat_list_rect() -> Rect { Rect::from_xywh(518, 168, 354, 20) }

pub fn cheat_card_rect(i: usize) -> Rect {
    let col = (i % 2) as i32;
    let row = (i / 2) as i32;
    let x = if col == 0 { 518 } else { 698 };
    Rect::from_xywh(x, 192 + row * 59, 174, 54)
}

// ============================================================================
// Hit Testing
// ============================================================================

pub fn hit_ui(x: i32, y: i32, tab: InspectorTab) -> Option<UiTarget> {
    // Row 1
    if path_input_rect().contains_point(x, y) { return Some(UiTarget::PathInput); }
    if save_rect().contains_point(x, y) { return Some(UiTarget::SaveProj); }
    if load_rect().contains_point(x, y) { return Some(UiTarget::LoadProj); }
    if export_csv_rect().contains_point(x, y) { return Some(UiTarget::ExportCsv); }
    if export_md_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if undo_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if prev_match_rect().contains_point(x, y) { return Some(UiTarget::PrevMatch); }
    if next_match_rect().contains_point(x, y) { return Some(UiTarget::NextMatch); }
    if redos_demo_rect().contains_point(x, y) { return Some(UiTarget::RedosDemo); }
    if reset_rect().contains_point(x, y) { return Some(UiTarget::ResetPreset); }
    if clear_rect().contains_point(x, y) { return Some(UiTarget::ClearAll); }

    // Row 2
    for i in 0..PRESET_COUNT {
        if preset_rect(i).contains_point(x, y) {
            return Some(UiTarget::Preset(i));
        }
    }

    // Row 3
    if pattern_input_rect().contains_point(x, y) { return Some(UiTarget::PatternInput); }
    for i in 0..4 {
        if flag_rect(i).contains_point(x, y) {
            return Some(UiTarget::Flag(i));
        }
    }

    // Left Workbench
    if text_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::TextScrollUp); }
    if text_scroll_dn_rect().contains_point(x, y) { return Some(UiTarget::TextScrollDn); }
    if test_text_rect().contains_point(x, y) { return Some(UiTarget::TestTextEditor); }
    if replace_input_rect().contains_point(x, y) { return Some(UiTarget::ReplaceInput); }
    if apply_replace_rect().contains_point(x, y) { return Some(UiTarget::ApplyReplace); }

    // Right Tabs
    for i in 0..4 {
        if tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::Tab(i));
        }
    }

    // Right Tab Body
    match tab {
        InspectorTab::Groups => {
            for i in 0..VISIBLE_MATCH_CHIPS {
                if match_chip_rect(i).contains_point(x, y) {
                    return Some(UiTarget::MatchChip(i));
                }
            }
            for i in 0..VISIBLE_GROUP_ROWS {
                if group_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::GroupRow(i));
                }
            }
            for i in 0..QUICK_CHIP_COUNT {
                if quick_chip_rect(i).contains_point(x, y) {
                    return Some(UiTarget::QuickChip(i));
                }
            }
        }
        InspectorTab::Explain => {
            if explain_up_rect().contains_point(x, y) { return Some(UiTarget::ExplainUp); }
            if explain_dn_rect().contains_point(x, y) { return Some(UiTarget::ExplainDn); }
            for i in 0..VISIBLE_EXPLAIN_ROWS {
                if explain_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::ExplainRow(i));
                }
            }
            for i in 0..QUICK_CHIP_COUNT {
                if quick_chip_rect(i).contains_point(x, y) {
                    return Some(UiTarget::QuickChip(i));
                }
            }
        }
        InspectorTab::Tests => {
            if run_tests_rect().contains_point(x, y) { return Some(UiTarget::RunTests); }
            if reset_tests_rect().contains_point(x, y) { return Some(UiTarget::ResetTests); }
            for i in 0..VISIBLE_TEST_CARDS {
                if test_expect_rect(i).contains_point(x, y) {
                    return Some(UiTarget::TestExpect(i));
                }
                if test_load_rect(i).contains_point(x, y) {
                    return Some(UiTarget::TestLoad(i));
                }
                if test_input_rect(i).contains_point(x, y) {
                    return Some(UiTarget::TestInput(i));
                }
            }
        }
        InspectorTab::Cheat => {
            for i in 0..CHEAT_CARD_COUNT {
                if cheat_card_rect(i).contains_point(x, y) {
                    return Some(UiTarget::CheatCard(i));
                }
            }
        }
    }

    None
}
