//! Pure-geometry layout and hit-testing for TypeFlow (820 x 560 window).
//! Shared between host unit tests and bare-metal `uitk` renderer.

use gui_core::Rect;

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIN_W: u32 = 820;
pub const WIN_H: u32 = 560;

pub const TITLEBAR_H: i32 = 32;
pub const HEADER_TOP: i32 = 32;
pub const HEADER_H: i32 = 44;
pub const HEADER_BOT: i32 = HEADER_TOP + HEADER_H; // 76
pub const STATUS_TOP: i32 = 534;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Practice = 0,
    Analytics = 1,
    Drills = 2,
}

impl ActiveTab {
    pub const ALL: [ActiveTab; 3] = [ActiveTab::Practice, ActiveTab::Analytics, ActiveTab::Drills];

    pub const fn label(self) -> &'static str {
        match self {
            ActiveTab::Practice => "Practice",
            ActiveTab::Analytics => "Analytics",
            ActiveTab::Drills => "Drills",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(ActiveTab),
    HeaderRestart,
    // Practice view controls
    Category(usize),
    Duration(usize),
    TogglePunct,
    PrevSnippet,
    NextSnippet,
    RestartBtn,
    TypingArea,
    QuickActionPrimary,
    QuickActionSecondary,
    // Analytics view controls
    HistoryRow(usize),
    ClearHistoryBtn,
    // Drills view controls
    DrillFilter(usize), // 0=All, 1=Prose, 2=Rust, 3=Python, 4=Custom
    DrillRow(usize),
    EditorTitle,
    EditorBody,
    SaveCustomBtn,
    PracticeDrillBtn,
    NewCustomBtn,
    QuickTemplate(usize),
}

// ── Top navigation header ──────────────────────────────────────────────────

pub fn app_control_rect() -> Rect {
    Rect::from_xywh(0, 0, WIN_W as i32, TITLEBAR_H)
}

pub fn header_rect() -> Rect {
    Rect::new(1, HEADER_TOP, WIN_W as i32 - 1, HEADER_BOT)
}

pub fn tab_track_rect() -> Rect {
    Rect::from_xywh(228, 38, 300, 32)
}

pub fn tab_rect(tab: ActiveTab) -> Rect {
    let idx = tab as i32;
    Rect::from_xywh(232 + idx * 98, 41, 94, 26)
}

pub fn header_pb_chip_rect() -> Rect {
    Rect::from_xywh(546, 42, 92, 24)
}

pub fn header_runs_chip_rect() -> Rect {
    Rect::from_xywh(644, 42, 76, 24)
}

pub fn header_restart_rect() -> Rect {
    Rect::from_xywh(728, 41, 74, 26)
}

// ── Practice view geometry ─────────────────────────────────────────────────

pub fn mode_bar_rect() -> Rect {
    Rect::from_xywh(18, 84, 784, 34)
}

pub fn category_rect(idx: usize) -> Rect {
    let widths = [64, 58, 68, 70];
    let mut x = 24;
    for &w in widths.iter().take(idx) {
        x += w + 4;
    }
    let w = widths.get(idx).copied().unwrap_or(64);
    Rect::from_xywh(x, 89, w, 24)
}

pub fn duration_rect(idx: usize) -> Rect {
    let widths = [40, 40, 40, 46];
    let mut x = 314;
    for &w in widths.iter().take(idx) {
        x += w + 4;
    }
    let w = widths.get(idx).copied().unwrap_or(40);
    Rect::from_xywh(x, 89, w, 24)
}

pub fn punct_toggle_rect() -> Rect {
    Rect::from_xywh(506, 89, 76, 24)
}

pub fn prev_snippet_rect() -> Rect {
    Rect::from_xywh(604, 89, 26, 24)
}

pub fn snippet_counter_rect() -> Rect {
    Rect::from_xywh(632, 89, 44, 24)
}

pub fn next_snippet_rect() -> Rect {
    Rect::from_xywh(678, 89, 26, 24)
}

pub fn restart_btn_rect() -> Rect {
    Rect::from_xywh(714, 89, 82, 24)
}

pub fn kpi_card_rect(idx: usize) -> Rect {
    let w = 187;
    let gap = 12;
    Rect::from_xywh(18 + (idx as i32) * (w + gap), 126, w, 70)
}

pub fn typing_card_rect() -> Rect {
    Rect::from_xywh(18, 206, 784, 182)
}

pub fn typing_header_rect() -> Rect {
    Rect::from_xywh(32, 214, 756, 22)
}

pub fn typing_viewport_rect() -> Rect {
    Rect::from_xywh(32, 242, 756, 134)
}

pub fn practice_chart_card_rect() -> Rect {
    Rect::from_xywh(18, 398, 514, 128)
}

pub fn practice_side_card_rect() -> Rect {
    Rect::from_xywh(544, 398, 258, 128)
}

pub fn practice_side_content_rect() -> Rect {
    Rect::from_xywh(556, 404, 234, 80)
}

pub fn quick_action_primary_rect() -> Rect {
    Rect::from_xywh(556, 490, 112, 26)
}

pub fn quick_action_secondary_rect() -> Rect {
    Rect::from_xywh(678, 490, 112, 26)
}

// ── Analytics view geometry ────────────────────────────────────────────────

pub fn analytics_kpi_rect(idx: usize) -> Rect {
    let w = 187;
    let gap = 12;
    Rect::from_xywh(18 + (idx as i32) * (w + gap), 84, w, 64)
}

pub fn analytics_chart_rect() -> Rect {
    Rect::from_xywh(18, 158, 496, 174)
}

pub fn analytics_pb_matrix_rect() -> Rect {
    Rect::from_xywh(526, 158, 276, 174)
}

pub fn analytics_runs_rect() -> Rect {
    Rect::from_xywh(18, 342, 408, 184)
}

pub fn analytics_runs_header_rect() -> Rect {
    Rect::from_xywh(26, 348, 392, 32)
}

pub fn analytics_run_row_rect(row: usize) -> Rect {
    Rect::from_xywh(26, 385 + (row as i32) * 23, 392, 21)
}

pub fn analytics_heatmap_rect() -> Rect {
    Rect::from_xywh(438, 342, 364, 184)
}

pub fn analytics_heatmap_body_rect() -> Rect {
    Rect::from_xywh(448, 378, 344, 140)
}

pub fn analytics_clear_btn_rect() -> Rect {
    Rect::from_xywh(686, 348, 108, 22)
}

// ── Drills view geometry ───────────────────────────────────────────────────

pub fn drills_list_panel_rect() -> Rect {
    Rect::from_xywh(18, 84, 346, 442)
}

pub fn drills_list_header_rect() -> Rect {
    Rect::from_xywh(28, 90, 326, 22)
}

pub fn drill_filter_rect(idx: usize) -> Rect {
    let widths = [44, 58, 52, 64, 68];
    let mut x = 28;
    for &w in widths.iter().take(idx) {
        x += w + 4;
    }
    let w = widths.get(idx).copied().unwrap_or(52);
    Rect::from_xywh(x, 116, w, 24)
}

pub const DRILL_VISIBLE_ROWS: usize = 9;

pub fn drill_row_rect(row: usize) -> Rect {
    Rect::from_xywh(28, 150 + (row as i32) * 40, 326, 35)
}

pub fn drills_editor_panel_rect() -> Rect {
    Rect::from_xywh(376, 84, 426, 442)
}

pub fn editor_title_rect() -> Rect {
    Rect::from_xywh(392, 156, 394, 30)
}

pub fn editor_body_rect() -> Rect {
    Rect::from_xywh(392, 212, 394, 202)
}

pub fn quick_template_rect(idx: usize) -> Rect {
    let w = 126;
    Rect::from_xywh(392 + (idx as i32) * (w + 8), 426, w, 24)
}

pub fn save_custom_btn_rect() -> Rect {
    Rect::from_xywh(392, 476, 128, 32)
}

pub fn practice_drill_btn_rect() -> Rect {
    Rect::from_xywh(528, 476, 134, 32)
}

pub fn new_custom_btn_rect() -> Rect {
    Rect::from_xywh(670, 476, 116, 32)
}

pub fn status_bar_rect() -> Rect {
    Rect::new(1, STATUS_TOP, WIN_W as i32 - 1, WIN_H as i32 - 1)
}

// ── Hit testing ────────────────────────────────────────────────────────────

pub fn hit_test(tab: ActiveTab, x: i32, y: i32, history_rows: usize, drill_rows: usize) -> Option<Hit> {
    for t in ActiveTab::ALL {
        if tab_rect(t).contains_point(x, y) {
            return Some(Hit::Tab(t));
        }
    }
    if header_restart_rect().contains_point(x, y) {
        return Some(Hit::HeaderRestart);
    }

    match tab {
        ActiveTab::Practice => {
            for i in 0..4 {
                if category_rect(i).contains_point(x, y) {
                    return Some(Hit::Category(i));
                }
            }
            for i in 0..4 {
                if duration_rect(i).contains_point(x, y) {
                    return Some(Hit::Duration(i));
                }
            }
            if punct_toggle_rect().contains_point(x, y) {
                return Some(Hit::TogglePunct);
            }
            if prev_snippet_rect().contains_point(x, y) {
                return Some(Hit::PrevSnippet);
            }
            if next_snippet_rect().contains_point(x, y) {
                return Some(Hit::NextSnippet);
            }
            if restart_btn_rect().contains_point(x, y) {
                return Some(Hit::RestartBtn);
            }
            if typing_card_rect().contains_point(x, y) {
                return Some(Hit::TypingArea);
            }
            if quick_action_primary_rect().contains_point(x, y) {
                return Some(Hit::QuickActionPrimary);
            }
            if quick_action_secondary_rect().contains_point(x, y) {
                return Some(Hit::QuickActionSecondary);
            }
            None
        }
        ActiveTab::Analytics => {
            if analytics_clear_btn_rect().contains_point(x, y) {
                return Some(Hit::ClearHistoryBtn);
            }
            let count = history_rows.min(6);
            for i in 0..count {
                if analytics_run_row_rect(i).contains_point(x, y) {
                    return Some(Hit::HistoryRow(i));
                }
            }
            None
        }
        ActiveTab::Drills => {
            for i in 0..5 {
                if drill_filter_rect(i).contains_point(x, y) {
                    return Some(Hit::DrillFilter(i));
                }
            }
            let count = drill_rows.min(DRILL_VISIBLE_ROWS);
            for i in 0..count {
                if drill_row_rect(i).contains_point(x, y) {
                    return Some(Hit::DrillRow(i));
                }
            }
            if editor_title_rect().contains_point(x, y) {
                return Some(Hit::EditorTitle);
            }
            if editor_body_rect().contains_point(x, y) {
                return Some(Hit::EditorBody);
            }
            for i in 0..3 {
                if quick_template_rect(i).contains_point(x, y) {
                    return Some(Hit::QuickTemplate(i));
                }
            }
            if save_custom_btn_rect().contains_point(x, y) {
                return Some(Hit::SaveCustomBtn);
            }
            if practice_drill_btn_rect().contains_point(x, y) {
                return Some(Hit::PracticeDrillBtn);
            }
            if new_custom_btn_rect().contains_point(x, y) {
                return Some(Hit::NewCustomBtn);
            }
            None
        }
    }
}
