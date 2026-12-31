//! Pure-integer layout geometry and hit-testing for CardDeck FSRS.
//! Compiles on both host (`cargo test`) and `target_os = "none"`.
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use gui_core::Rect;

pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;
pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const TITLEBAR_H: i32 = 32;

pub const TOPBAR_TOP: i32 = TITLEBAR_H;
pub const TOPBAR_BOT: i32 = 72;
pub const STATUS_TOP: i32 = 532;
pub const STATUS_BOT: i32 = 559;

pub const SIDEBAR_LEFT: i32 = 1;
pub const SIDEBAR_RIGHT: i32 = 218;
pub const CONTENT_LEFT: i32 = 219;
pub const CONTENT_RIGHT: i32 = 819;

pub const DECK_ROW_H: i32 = 52;
pub const DECK_ROW_GAP: i32 = 6;
pub const BROWSE_ROW_H: i32 = 30;
pub const BROWSE_VISIBLE_ROWS: usize = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Study = 0,
    Browse = 1,
    Stats = 2,
    Csv = 3,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Study, Tab::Browse, Tab::Stats, Tab::Csv];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Study => "Study",
            Tab::Browse => "Browse",
            Tab::Stats => "Stats",
            Tab::Csv => "CSV",
        }
    }

    pub fn next(self) -> Tab {
        match self {
            Tab::Study => Tab::Browse,
            Tab::Browse => Tab::Stats,
            Tab::Stats => Tab::Csv,
            Tab::Csv => Tab::Study,
        }
    }

    pub fn prev(self) -> Tab {
        match self {
            Tab::Study => Tab::Csv,
            Tab::Browse => Tab::Study,
            Tab::Stats => Tab::Browse,
            Tab::Csv => Tab::Stats,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(Tab),
    Undo,
    QuickAddCard,
    NewDeckToggle,
    NewDeckInput,
    NewDeckConfirm,
    DeckRow(usize),
    // Study controls
    CardSurface,
    ShowAnswer,
    ToggleHint,
    SkipCard,
    Rate(u8), // 1=Again, 2=Hard, 3=Good, 4=Easy
    AdvanceDay,
    CramDeck,
    ResetDeck,
    // Browse controls
    SearchInput,
    BrowseAddBtn,
    BrowseEditBtn,
    BrowseResetBtn,
    BrowseDeleteBtn,
    BrowseRow(usize),
    EditorFrontInput,
    EditorBackInput,
    EditorHintInput,
    EditorSave,
    EditorCancel,
    // Stats controls
    RetentionOption(u8), // 85, 90, 95
    // CSV controls
    CsvPathInput,
    CsvExportFile,
    CsvImportFile,
    CsvLoadDemo,
    CsvSaveState,
    CsvCopyClip,
    CsvPasteClip,
}

/// Reserved root app control rect inside the window titlebar.
pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
}

/// Top bar mode tab rect (index 0..4).
pub fn tab_rect(tab: Tab) -> Rect {
    let idx = tab as i32;
    Rect::from_xywh(150 + idx * 88, 38, 82, 28)
}

pub fn undo_btn_rect() -> Rect {
    Rect::from_xywh(666, 38, 66, 28)
}

pub fn quick_add_btn_rect() -> Rect {
    Rect::from_xywh(740, 38, 68, 28)
}

pub fn day_pill_rect() -> Rect {
    Rect::from_xywh(510, 39, 148, 26)
}

pub fn new_deck_btn_rect() -> Rect {
    Rect::from_xywh(148, 79, 60, 22)
}

pub fn new_deck_input_rect() -> Rect {
    Rect::from_xywh(10, 108, 152, 26)
}

pub fn new_deck_confirm_rect() -> Rect {
    Rect::from_xywh(166, 108, 42, 26)
}

pub fn deck_list_area(adding_deck: bool) -> Rect {
    let top = if adding_deck { 142 } else { 108 };
    Rect::new(10, top, 208, 396)
}

pub fn deck_row_rect(visible_idx: usize, adding_deck: bool) -> Rect {
    let area = deck_list_area(adding_deck);
    let y = area.top + (visible_idx as i32) * (DECK_ROW_H + DECK_ROW_GAP);
    Rect::from_xywh(area.left, y, area.width(), DECK_ROW_H)
}

pub fn deck_summary_rect() -> Rect {
    Rect::new(10, 402, 208, 524)
}

pub fn status_bar_rect() -> Rect {
    Rect::new(10, STATUS_TOP + 2, WIN_W as i32 - 10, STATUS_BOT - 1)
}

// --- Study View Rects ---

pub fn study_header_rect() -> Rect {
    Rect::new(235, 82, 803, 110)
}

pub fn study_card_rect() -> Rect {
    Rect::new(235, 132, 803, 416)
}

pub fn study_card_meta_rect() -> Rect {
    Rect::new(253, 148, 785, 174)
}

pub fn study_question_unflipped_rect() -> Rect {
    Rect::new(259, 194, 779, 360)
}

pub fn study_hint_unflipped_rect() -> Rect {
    Rect::new(259, 364, 779, 398)
}

pub fn study_question_flipped_rect() -> Rect {
    Rect::new(259, 188, 779, 254)
}

pub fn study_answer_flipped_rect() -> Rect {
    Rect::new(255, 258, 783, 400)
}

pub fn study_hint_flipped_rect() -> Rect {
    Rect::new(267, 376, 771, 398)
}

pub fn study_hint_btn_rect() -> Rect {
    Rect::from_xywh(235, 438, 110, 46)
}

pub fn study_show_answer_rect() -> Rect {
    Rect::from_xywh(359, 438, 320, 46)
}

pub fn study_skip_btn_rect() -> Rect {
    Rect::from_xywh(693, 438, 110, 46)
}

pub fn study_rate_btn_rect(rating: u8) -> Rect {
    let idx = (rating.saturating_sub(1).min(3)) as i32;
    Rect::from_xywh(235 + idx * 144, 432, 136, 60)
}

pub fn study_done_advance_rect() -> Rect {
    Rect::from_xywh(255, 438, 180, 46)
}

pub fn study_done_cram_rect() -> Rect {
    Rect::from_xywh(449, 438, 180, 46)
}

pub fn study_done_reset_rect() -> Rect {
    Rect::from_xywh(643, 438, 140, 46)
}

// --- Browse View Rects ---

pub fn browse_search_rect() -> Rect {
    Rect::from_xywh(235, 84, 260, 28)
}

pub fn browse_add_btn_rect() -> Rect {
    Rect::from_xywh(503, 84, 92, 28)
}

pub fn browse_edit_btn_rect() -> Rect {
    Rect::from_xywh(603, 84, 58, 28)
}

pub fn browse_reset_btn_rect() -> Rect {
    Rect::from_xywh(669, 84, 62, 28)
}

pub fn browse_delete_btn_rect() -> Rect {
    Rect::from_xywh(739, 84, 64, 28)
}

pub fn browse_table_header_rect() -> Rect {
    Rect::new(235, 120, 803, 144)
}

pub fn browse_list_rect() -> Rect {
    Rect::new(235, 146, 803, 356)
}

pub fn browse_row_rect(visible_idx: usize) -> Rect {
    let y = 146 + (visible_idx as i32) * BROWSE_ROW_H;
    Rect::from_xywh(235, y, 568, BROWSE_ROW_H - 2)
}

pub fn browse_detail_rect() -> Rect {
    Rect::new(235, 364, 803, 524)
}

pub fn browse_inspector_meta_rect() -> Rect {
    Rect::new(249, 372, 789, 394)
}

pub fn browse_inspector_q_rect() -> Rect {
    Rect::new(249, 396, 789, 420)
}

pub fn browse_inspector_a_rect() -> Rect {
    Rect::new(249, 422, 789, 496)
}

pub fn browse_inspector_hint_rect() -> Rect {
    Rect::new(249, 498, 789, 518)
}

pub fn editor_front_rect() -> Rect {
    Rect::from_xywh(305, 376, 486, 28)
}

pub fn editor_back_rect() -> Rect {
    Rect::from_xywh(305, 412, 486, 28)
}

pub fn editor_hint_rect() -> Rect {
    Rect::from_xywh(305, 448, 486, 28)
}

pub fn editor_save_rect() -> Rect {
    Rect::from_xywh(595, 484, 110, 30)
}

pub fn editor_cancel_rect() -> Rect {
    Rect::from_xywh(713, 484, 78, 30)
}

// --- Stats View Rects ---

pub fn stats_kpi_rect(idx: usize) -> Rect {
    let i = (idx.min(3)) as i32;
    Rect::from_xywh(235 + i * 144, 82, 136, 66)
}

pub fn stats_retention_slider_rect() -> Rect {
    Rect::from_xywh(235, 158, 182, 28)
}

pub fn stats_retention_btn_rect(pct: u8) -> Rect {
    let idx = match pct {
        85 => 0,
        90 => 1,
        _ => 2,
    };
    Rect::from_xywh(422 + idx * 66, 158, 58, 28)
}

pub fn stats_advance_day_rect() -> Rect {
    Rect::from_xywh(667, 158, 136, 28)
}

pub fn stats_curve_card_rect() -> Rect {
    Rect::new(235, 198, 525, 418)
}

pub fn stats_forecast_card_rect() -> Rect {
    Rect::new(537, 198, 803, 418)
}

pub fn stats_maturity_card_rect() -> Rect {
    Rect::new(235, 428, 803, 524)
}

// --- CSV View Rects ---

pub fn csv_path_rect() -> Rect {
    Rect::from_xywh(310, 84, 493, 28)
}

pub fn csv_export_btn_rect() -> Rect {
    Rect::from_xywh(235, 122, 136, 30)
}

pub fn csv_import_btn_rect() -> Rect {
    Rect::from_xywh(379, 122, 136, 30)
}

pub fn csv_demo_btn_rect() -> Rect {
    Rect::from_xywh(523, 122, 136, 30)
}

pub fn csv_save_btn_rect() -> Rect {
    Rect::from_xywh(667, 122, 136, 30)
}

pub fn csv_copy_btn_rect() -> Rect {
    Rect::from_xywh(235, 160, 156, 28)
}

pub fn csv_paste_btn_rect() -> Rect {
    Rect::from_xywh(401, 160, 174, 28)
}

pub fn csv_preview_rect() -> Rect {
    Rect::new(235, 198, 803, 524)
}

/// Snapshot of dynamic layout flags needed for exact hit-testing.
#[derive(Debug, Clone, Copy)]
pub struct HitContext {
    pub tab: Tab,
    pub adding_deck: bool,
    pub deck_count: usize,
    pub deck_scroll: usize,
    pub has_active_card: bool,
    pub showing_answer: bool,
    pub browse_filtered_count: usize,
    pub browse_scroll: usize,
    pub editing_card: bool,
}

/// Pure hit-test from window-local `(x, y)` to a semantic `Hit`.
pub fn hit_test(x: i32, y: i32, ctx: HitContext) -> Option<Hit> {
    if y < TITLEBAR_H || y >= STATUS_TOP {
        return None;
    }

    // Top bar
    for t in Tab::ALL {
        if tab_rect(t).contains_point(x, y) {
            return Some(Hit::Tab(t));
        }
    }
    if undo_btn_rect().contains_point(x, y) {
        return Some(Hit::Undo);
    }
    if quick_add_btn_rect().contains_point(x, y) {
        return Some(Hit::QuickAddCard);
    }

    // Left sidebar
    if new_deck_btn_rect().contains_point(x, y) {
        return Some(Hit::NewDeckToggle);
    }
    if ctx.adding_deck {
        if new_deck_input_rect().contains_point(x, y) {
            return Some(Hit::NewDeckInput);
        }
        if new_deck_confirm_rect().contains_point(x, y) {
            return Some(Hit::NewDeckConfirm);
        }
    }
    let deck_area = deck_list_area(ctx.adding_deck);
    if deck_area.contains_point(x, y) {
        let max_vis = if ctx.adding_deck { 4 } else { 5 };
        for vis in 0..max_vis {
            let deck_idx = ctx.deck_scroll + vis;
            if deck_idx >= ctx.deck_count {
                break;
            }
            let r = deck_row_rect(vis, ctx.adding_deck);
            if r.bottom <= deck_area.bottom + 2 && r.contains_point(x, y) {
                return Some(Hit::DeckRow(deck_idx));
            }
        }
    }

    // Main content pane
    match ctx.tab {
        Tab::Study => {
            if ctx.has_active_card {
                if study_card_rect().contains_point(x, y) {
                    return Some(Hit::CardSurface);
                }
                if !ctx.showing_answer {
                    if study_show_answer_rect().contains_point(x, y) {
                        return Some(Hit::ShowAnswer);
                    }
                    if study_hint_btn_rect().contains_point(x, y) {
                        return Some(Hit::ToggleHint);
                    }
                    if study_skip_btn_rect().contains_point(x, y) {
                        return Some(Hit::SkipCard);
                    }
                } else {
                    for rating in 1u8..=4 {
                        if study_rate_btn_rect(rating).contains_point(x, y) {
                            return Some(Hit::Rate(rating));
                        }
                    }
                }
            } else {
                if study_done_advance_rect().contains_point(x, y) {
                    return Some(Hit::AdvanceDay);
                }
                if study_done_cram_rect().contains_point(x, y) {
                    return Some(Hit::CramDeck);
                }
                if study_done_reset_rect().contains_point(x, y) {
                    return Some(Hit::ResetDeck);
                }
            }
        }
        Tab::Browse => {
            if browse_search_rect().contains_point(x, y) {
                return Some(Hit::SearchInput);
            }
            if browse_add_btn_rect().contains_point(x, y) {
                return Some(Hit::BrowseAddBtn);
            }
            if browse_edit_btn_rect().contains_point(x, y) {
                return Some(Hit::BrowseEditBtn);
            }
            if browse_reset_btn_rect().contains_point(x, y) {
                return Some(Hit::BrowseResetBtn);
            }
            if browse_delete_btn_rect().contains_point(x, y) {
                return Some(Hit::BrowseDeleteBtn);
            }
            for vis in 0..BROWSE_VISIBLE_ROWS {
                let row_idx = ctx.browse_scroll + vis;
                if row_idx >= ctx.browse_filtered_count {
                    break;
                }
                if browse_row_rect(vis).contains_point(x, y) {
                    return Some(Hit::BrowseRow(row_idx));
                }
            }
            if ctx.editing_card {
                if editor_front_rect().contains_point(x, y) {
                    return Some(Hit::EditorFrontInput);
                }
                if editor_back_rect().contains_point(x, y) {
                    return Some(Hit::EditorBackInput);
                }
                if editor_hint_rect().contains_point(x, y) {
                    return Some(Hit::EditorHintInput);
                }
                if editor_save_rect().contains_point(x, y) {
                    return Some(Hit::EditorSave);
                }
                if editor_cancel_rect().contains_point(x, y) {
                    return Some(Hit::EditorCancel);
                }
            }
        }
        Tab::Stats => {
            for pct in [85u8, 90, 95] {
                if stats_retention_btn_rect(pct).contains_point(x, y) {
                    return Some(Hit::RetentionOption(pct));
                }
            }
            if stats_advance_day_rect().contains_point(x, y) {
                return Some(Hit::AdvanceDay);
            }
        }
        Tab::Csv => {
            if csv_path_rect().contains_point(x, y) {
                return Some(Hit::CsvPathInput);
            }
            if csv_export_btn_rect().contains_point(x, y) {
                return Some(Hit::CsvExportFile);
            }
            if csv_import_btn_rect().contains_point(x, y) {
                return Some(Hit::CsvImportFile);
            }
            if csv_demo_btn_rect().contains_point(x, y) {
                return Some(Hit::CsvLoadDemo);
            }
            if csv_save_btn_rect().contains_point(x, y) {
                return Some(Hit::CsvSaveState);
            }
            if csv_copy_btn_rect().contains_point(x, y) {
                return Some(Hit::CsvCopyClip);
            }
            if csv_paste_btn_rect().contains_point(x, y) {
                return Some(Hit::CsvPasteClip);
            }
        }
    }

    None
}
