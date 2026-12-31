//! NovelCraft — Pure-integer `880x580` layout geometry and hit-testing.
//! Guarantees strictly in-bounds, zero-overlap rects across Editor (Normal & Focus),
//! Corkboard (2x3 grid), and Story Bible modes.

use gui_core::Rect;

use crate::engine::NovelDocument;
use crate::model::{scenes_mentioning_card, ViewMode};

pub const WIN_X: i32 = 68;
pub const WIN_Y: i32 = 46;
pub const WIN_W: i32 = 880;
pub const WIN_H: i32 = 580;
pub const TITLEBAR_H: i32 = 32;

/// Titlebar command-controller region for `NID_APP_CTL` (`id=1`), strictly disjoint from
/// toolbar controls (`y >= 32`) and window caption buttons on the right.
pub const fn app_control_rect() -> Rect { Rect::from_xywh(8, 4, 780, 24) }

pub const TOOLBAR_RECT: Rect = Rect::from_xywh(0, TITLEBAR_H, WIN_W, 36);
pub const WORKSPACE_RECT: Rect = Rect::from_xywh(0, 68, 880, 484);
pub const STATUS_RECT: Rect = Rect::from_xywh(0, 552, 880, 28);

// Editor panels
pub const BINDER_RECT: Rect = Rect::from_xywh(0, 68, 196, 484);
pub const EDITOR_PANEL_RECT: Rect = Rect::from_xywh(196, 68, 460, 484);
pub const INSPECTOR_RECT: Rect = Rect::from_xywh(656, 68, 224, 484);

// Story Bible panels
pub const BIBLE_LIST_RECT: Rect = Rect::from_xywh(0, 68, 276, 484);
pub const BIBLE_DETAIL_RECT: Rect = Rect::from_xywh(276, 68, 604, 484);

pub const MAX_MENTION_CHIPS: usize = 6;

// ============================================================================
// Top Toolbar Rects (y = 37..63, h = 26)
// ============================================================================

pub const fn mode_tab_rect(idx: usize) -> Rect {
    match idx {
        0 => Rect::from_xywh(8, 37, 66, 26),
        1 => Rect::from_xywh(78, 37, 84, 26),
        _ => Rect::from_xywh(166, 37, 88, 26),
    }
}

pub const fn focus_btn_rect() -> Rect { Rect::from_xywh(266, 37, 54, 26) }
pub const fn theme_btn_rect() -> Rect { Rect::from_xywh(324, 37, 54, 26) }
pub const fn undo_btn_rect() -> Rect { Rect::from_xywh(384, 37, 48, 26) }
pub const fn redo_btn_rect() -> Rect { Rect::from_xywh(436, 37, 48, 26) }
pub const fn snap_btn_rect() -> Rect { Rect::from_xywh(488, 37, 48, 26) }

pub const fn save_btn_rect() -> Rect { Rect::from_xywh(548, 37, 48, 26) }
pub const fn load_btn_rect() -> Rect { Rect::from_xywh(600, 37, 48, 26) }
pub const fn epub_btn_rect() -> Rect { Rect::from_xywh(654, 37, 64, 26) }
pub const fn md_btn_rect() -> Rect { Rect::from_xywh(722, 37, 40, 26) }
pub const fn pdf_btn_rect() -> Rect { Rect::from_xywh(766, 37, 44, 26) }
pub const fn demo_btn_rect() -> Rect { Rect::from_xywh(814, 37, 56, 26) }

// ============================================================================
// Editor Mode — Left Binder Rects
// ============================================================================

/// Non-overlapping Binder header strip used as `Role::ScrollArea` parent for scene items.
pub const fn binder_list_rect() -> Rect { Rect::from_xywh(8, 70, 180, 22) }

pub const fn binder_book_card_rect() -> Rect { Rect::from_xywh(8, 94, 180, 38) }

pub const fn binder_scene_rect(slot: usize) -> Rect {
    Rect::from_xywh(8, 138 + (slot as i32) * 41, 180, 37)
}

pub const fn binder_add_rect() -> Rect { Rect::from_xywh(8, 474, 56, 26) }
pub const fn binder_dup_rect() -> Rect { Rect::from_xywh(68, 474, 40, 26) }
pub const fn binder_up_rect() -> Rect { Rect::from_xywh(112, 474, 36, 26) }
pub const fn binder_dn_rect() -> Rect { Rect::from_xywh(152, 474, 36, 26) }

pub const fn binder_del_rect() -> Rect { Rect::from_xywh(8, 506, 44, 26) }
pub const fn binder_status_rect() -> Rect { Rect::from_xywh(56, 506, 60, 26) }
pub const fn binder_scroll_up_rect() -> Rect { Rect::from_xywh(120, 506, 32, 26) }
pub const fn binder_scroll_dn_rect() -> Rect { Rect::from_xywh(156, 506, 32, 26) }

// ============================================================================
// Editor Mode — Center Manuscript Sheet Rects (Normal & Focus Mode)
// ============================================================================

pub const fn editor_sheet_rect(focus_mode: bool) -> Rect {
    if focus_mode {
        Rect::from_xywh(120, 78, 640, 464)
    } else {
        Rect::from_xywh(208, 78, 436, 464)
    }
}

pub const fn editor_title_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.left + 14, s.top + 10, s.width() - 120, 28)
}

pub const fn editor_status_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.right - 98, s.top + 10, 84, 28)
}

pub const fn editor_body_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.left + 14, s.top + 50, s.width() - 28, 374)
}

pub const fn editor_prev_scene_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.left + 14, s.bottom - 34, 54, 26)
}

pub const fn editor_next_scene_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.left + 72, s.bottom - 34, 54, 26)
}

pub const fn editor_break_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.left + 130, s.bottom - 34, 54, 26)
}

pub const fn editor_font_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.left + 188, s.bottom - 34, 52, 26)
}

pub const fn editor_scroll_up_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.right - 98, s.bottom - 34, 40, 26)
}

pub const fn editor_scroll_dn_rect(focus_mode: bool) -> Rect {
    let s = editor_sheet_rect(focus_mode);
    Rect::from_xywh(s.right - 54, s.bottom - 34, 40, 26)
}

// ============================================================================
// Editor Mode — Right Inspector Rects
// ============================================================================

pub const fn insp_synopsis_rect() -> Rect { Rect::from_xywh(666, 92, 204, 68) }
pub const fn insp_notes_rect() -> Rect { Rect::from_xywh(666, 184, 204, 58) }
pub const fn insp_ch_prev_rect() -> Rect { Rect::from_xywh(666, 250, 42, 24) }
pub const fn insp_ch_next_rect() -> Rect { Rect::from_xywh(828, 250, 42, 24) }
pub const fn insp_snap_save_rect() -> Rect { Rect::from_xywh(666, 280, 98, 24) }
pub const fn insp_snap_restore_rect() -> Rect { Rect::from_xywh(772, 280, 98, 24) }
pub const fn insp_metrics_rect() -> Rect { Rect::from_xywh(666, 312, 204, 132) }
pub const fn insp_goal_card_rect() -> Rect { Rect::from_xywh(666, 452, 204, 92) }
/// Daily goal progress gauge / adjustable slider region inside the goal card (above `-500`/`+500`).
pub const fn insp_goal_slider_rect() -> Rect { Rect::from_xywh(674, 456, 188, 54) }
pub const fn insp_goal_dec_rect() -> Rect { Rect::from_xywh(674, 516, 90, 22) }
pub const fn insp_goal_inc_rect() -> Rect { Rect::from_xywh(772, 516, 90, 22) }

// ============================================================================
// Corkboard Mode Rects (2 rows x 3 cols)
// ============================================================================

/// Non-overlapping Corkboard header strip used as `Role::ScrollArea` parent for cards.
pub const fn cork_list_rect() -> Rect { Rect::from_xywh(12, 76, 320, 26) }

pub const fn cork_add_rect() -> Rect { Rect::from_xywh(340, 76, 62, 26) }
pub const fn cork_dup_rect() -> Rect { Rect::from_xywh(406, 76, 48, 26) }
pub const fn cork_up_rect() -> Rect { Rect::from_xywh(458, 76, 62, 26) }
pub const fn cork_dn_rect() -> Rect { Rect::from_xywh(524, 76, 62, 26) }
pub const fn cork_status_rect() -> Rect { Rect::from_xywh(590, 76, 58, 26) }
pub const fn cork_open_rect() -> Rect { Rect::from_xywh(652, 76, 56, 26) }
pub const fn cork_del_rect() -> Rect { Rect::from_xywh(712, 76, 46, 26) }
pub const fn cork_prev_page_rect() -> Rect { Rect::from_xywh(764, 76, 50, 26) }
pub const fn cork_next_page_rect() -> Rect { Rect::from_xywh(818, 76, 50, 26) }

pub const fn cork_card_rect(slot: usize) -> Rect {
    let row = (slot / 3) as i32;
    let col = (slot % 3) as i32;
    Rect::from_xywh(12 + col * 290, 112 + row * 214, 276, 200)
}

/// Top-right status pill inside Corkboard card (strictly disjoint from `cork_card_body_rect`).
pub const fn cork_card_status_rect(slot: usize) -> Rect {
    let r = cork_card_rect(slot);
    Rect::from_xywh(r.right - 74, r.top + 10, 64, 22)
}

/// Main body area of Corkboard card (strictly disjoint from `cork_card_status_rect`).
pub const fn cork_card_body_rect(slot: usize) -> Rect {
    let r = cork_card_rect(slot);
    Rect::from_xywh(r.left, r.top + 36, r.width(), r.height() - 36)
}

// ============================================================================
// Story Bible Mode Rects
// ============================================================================

/// Non-overlapping Story Bible header strip used as `Role::ScrollArea` parent for dossier rows.
pub const fn bible_list_rect() -> Rect { Rect::from_xywh(10, 74, 256, 24) }

pub const fn bible_card_row_rect(slot: usize) -> Rect {
    Rect::from_xywh(10, 102 + (slot as i32) * 46, 256, 42)
}

pub const fn bible_add_char_rect() -> Rect { Rect::from_xywh(10, 480, 82, 26) }
pub const fn bible_add_world_rect() -> Rect { Rect::from_xywh(96, 480, 82, 26) }
pub const fn bible_dup_rect() -> Rect { Rect::from_xywh(182, 480, 84, 26) }
pub const fn bible_up_rect() -> Rect { Rect::from_xywh(10, 512, 82, 26) }
pub const fn bible_dn_rect() -> Rect { Rect::from_xywh(96, 512, 82, 26) }
pub const fn bible_del_rect() -> Rect { Rect::from_xywh(182, 512, 84, 26) }

pub const fn bible_toggle_kind_rect() -> Rect { Rect::from_xywh(754, 84, 106, 26) }
pub const fn bible_name_rect() -> Rect { Rect::from_xywh(290, 138, 576, 30) }
pub const fn bible_role_rect() -> Rect { Rect::from_xywh(290, 190, 576, 30) }
pub const fn bible_traits_rect() -> Rect { Rect::from_xywh(290, 242, 576, 30) }
pub const fn bible_notes_rect() -> Rect { Rect::from_xywh(290, 294, 576, 186) }

pub const fn bible_mention_chip_rect(slot: usize) -> Rect {
    Rect::from_xywh(290 + (slot as i32) * 96, 508, 90, 28)
}

// ============================================================================
// Hit Testing
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    // Top Toolbar
    ModeTab(usize),
    ToggleFocus,
    ToggleTheme,
    Undo,
    Redo,
    Snapshot,
    SaveJson,
    LoadJson,
    ExportEpub,
    ExportMd,
    ExportPdf,
    ReloadDemo,

    // Editor — Binder
    BinderScene(usize),
    BinderAdd,
    BinderDup,
    BinderUp,
    BinderDn,
    BinderDel,
    BinderStatus,
    BinderScrollUp,
    BinderScrollDn,

    // Editor — Center Sheet
    EditorTitle,
    EditorStatus,
    EditorBody,
    EditorPrevScene,
    EditorNextScene,
    EditorBreak,
    EditorFont,
    EditorScrollUp,
    EditorScrollDn,

    // Editor — Right Inspector
    InspSynopsis,
    InspNotes,
    InspChPrev,
    InspChNext,
    InspSnapSave,
    InspSnapRestore,
    InspGoalSlider,
    InspGoalDec,
    InspGoalInc,

    // Corkboard
    CorkAdd,
    CorkDup,
    CorkUp,
    CorkDn,
    CorkStatus,
    CorkOpen,
    CorkDel,
    CorkPrevPage,
    CorkNextPage,
    CorkCardStatus(usize),
    CorkCard(usize),

    // Story Bible
    BibleRow(usize),
    BibleAddChar,
    BibleAddWorld,
    BibleDup,
    BibleUp,
    BibleDn,
    BibleDel,
    BibleToggleKind,
    BibleName,
    BibleRole,
    BibleTraits,
    BibleNotes,
    BibleMentionChip(usize),
}

pub fn hit_ui(x: i32, y: i32, doc: &NovelDocument) -> Option<UiTarget> {
    // 1. Toolbar
    for i in 0..3 {
        if mode_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::ModeTab(i));
        }
    }
    if focus_btn_rect().contains_point(x, y) { return Some(UiTarget::ToggleFocus); }
    if theme_btn_rect().contains_point(x, y) { return Some(UiTarget::ToggleTheme); }
    if undo_btn_rect().contains_point(x, y) { return Some(UiTarget::Undo); }
    if redo_btn_rect().contains_point(x, y) { return Some(UiTarget::Redo); }
    if snap_btn_rect().contains_point(x, y) { return Some(UiTarget::Snapshot); }
    if save_btn_rect().contains_point(x, y) { return Some(UiTarget::SaveJson); }
    if load_btn_rect().contains_point(x, y) { return Some(UiTarget::LoadJson); }
    if epub_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportEpub); }
    if md_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportMd); }
    if pdf_btn_rect().contains_point(x, y) { return Some(UiTarget::ExportPdf); }
    if demo_btn_rect().contains_point(x, y) { return Some(UiTarget::ReloadDemo); }

    // 2. Active Mode Workspace
    match doc.mode {
        ViewMode::Editor => {
            if !doc.focus_mode {
                let (b_start, b_end) = doc.visible_binder_range();
                for slot in 0..(b_end - b_start) {
                    if binder_scene_rect(slot).contains_point(x, y) {
                        return Some(UiTarget::BinderScene(slot));
                    }
                }
                if binder_add_rect().contains_point(x, y) { return Some(UiTarget::BinderAdd); }
                if binder_dup_rect().contains_point(x, y) { return Some(UiTarget::BinderDup); }
                if binder_up_rect().contains_point(x, y) { return Some(UiTarget::BinderUp); }
                if binder_dn_rect().contains_point(x, y) { return Some(UiTarget::BinderDn); }
                if binder_del_rect().contains_point(x, y) { return Some(UiTarget::BinderDel); }
                if binder_status_rect().contains_point(x, y) { return Some(UiTarget::BinderStatus); }
                if binder_scroll_up_rect().contains_point(x, y) { return Some(UiTarget::BinderScrollUp); }
                if binder_scroll_dn_rect().contains_point(x, y) { return Some(UiTarget::BinderScrollDn); }

                if insp_synopsis_rect().contains_point(x, y) { return Some(UiTarget::InspSynopsis); }
                if insp_notes_rect().contains_point(x, y) { return Some(UiTarget::InspNotes); }
                if insp_ch_prev_rect().contains_point(x, y) { return Some(UiTarget::InspChPrev); }
                if insp_ch_next_rect().contains_point(x, y) { return Some(UiTarget::InspChNext); }
                if insp_snap_save_rect().contains_point(x, y) { return Some(UiTarget::InspSnapSave); }
                if insp_snap_restore_rect().contains_point(x, y) { return Some(UiTarget::InspSnapRestore); }
                if insp_goal_slider_rect().contains_point(x, y) { return Some(UiTarget::InspGoalSlider); }
                if insp_goal_dec_rect().contains_point(x, y) { return Some(UiTarget::InspGoalDec); }
                if insp_goal_inc_rect().contains_point(x, y) { return Some(UiTarget::InspGoalInc); }
            }

            let fm = doc.focus_mode;
            if editor_title_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorTitle); }
            if editor_status_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorStatus); }
            if editor_body_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorBody); }
            if editor_prev_scene_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorPrevScene); }
            if editor_next_scene_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorNextScene); }
            if editor_break_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorBreak); }
            if editor_font_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorFont); }
            if editor_scroll_up_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorScrollUp); }
            if editor_scroll_dn_rect(fm).contains_point(x, y) { return Some(UiTarget::EditorScrollDn); }
        }
        ViewMode::Corkboard => {
            if cork_add_rect().contains_point(x, y) { return Some(UiTarget::CorkAdd); }
            if cork_dup_rect().contains_point(x, y) { return Some(UiTarget::CorkDup); }
            if cork_up_rect().contains_point(x, y) { return Some(UiTarget::CorkUp); }
            if cork_dn_rect().contains_point(x, y) { return Some(UiTarget::CorkDn); }
            if cork_status_rect().contains_point(x, y) { return Some(UiTarget::CorkStatus); }
            if cork_open_rect().contains_point(x, y) { return Some(UiTarget::CorkOpen); }
            if cork_del_rect().contains_point(x, y) { return Some(UiTarget::CorkDel); }
            if cork_prev_page_rect().contains_point(x, y) { return Some(UiTarget::CorkPrevPage); }
            if cork_next_page_rect().contains_point(x, y) { return Some(UiTarget::CorkNextPage); }

            let (c_start, c_end) = doc.visible_corkboard_range();
            for slot in 0..(c_end - c_start) {
                if cork_card_status_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::CorkCardStatus(slot));
                }
                if cork_card_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::CorkCard(slot));
                }
            }
        }
        ViewMode::StoryBible => {
            let (s_start, s_end) = doc.visible_bible_range();
            for slot in 0..(s_end - s_start) {
                if bible_card_row_rect(slot).contains_point(x, y) {
                    return Some(UiTarget::BibleRow(slot));
                }
            }
            if bible_add_char_rect().contains_point(x, y) { return Some(UiTarget::BibleAddChar); }
            if bible_add_world_rect().contains_point(x, y) { return Some(UiTarget::BibleAddWorld); }
            if bible_dup_rect().contains_point(x, y) { return Some(UiTarget::BibleDup); }
            if bible_up_rect().contains_point(x, y) { return Some(UiTarget::BibleUp); }
            if bible_dn_rect().contains_point(x, y) { return Some(UiTarget::BibleDn); }
            if bible_del_rect().contains_point(x, y) { return Some(UiTarget::BibleDel); }

            if bible_toggle_kind_rect().contains_point(x, y) { return Some(UiTarget::BibleToggleKind); }
            if bible_name_rect().contains_point(x, y) { return Some(UiTarget::BibleName); }
            if bible_role_rect().contains_point(x, y) { return Some(UiTarget::BibleRole); }
            if bible_traits_rect().contains_point(x, y) { return Some(UiTarget::BibleTraits); }
            if bible_notes_rect().contains_point(x, y) { return Some(UiTarget::BibleNotes); }

            if let Some(card) = doc.active_card() {
                let hits = scenes_mentioning_card(&doc.scenes, card);
                for slot in 0..hits.len().min(MAX_MENTION_CHIPS) {
                    if bible_mention_chip_rect(slot).contains_point(x, y) {
                        return Some(UiTarget::BibleMentionChip(slot));
                    }
                }
            }
        }
    }

    None
}
