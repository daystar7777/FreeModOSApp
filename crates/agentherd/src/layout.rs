//! Precision pure-integer layout geometry for `AgentHerd` (`960 x 640`).
//! Every semantic & interactive control rectangle across all 5 tabs is strictly in-bounds
//! `(0..WIN_W, 32..WIN_H)` and pairwise disjoint (verified by host unit tests).

use gui_core::Rect;

use crate::model::WorkspaceTab;

pub const WIN_X: i32 = 32;
pub const WIN_Y: i32 = 20;
pub const WIN_W: i32 = 960;
pub const WIN_H: i32 = 640;

pub const VISIBLE_LANES: usize = 8;
pub const VISIBLE_TASKS: usize = 8;
pub const VISIBLE_MSGS: usize = 10;
pub const VISIBLE_DIFF_FILES: usize = 4;
pub const VISIBLE_DIFF_LINES: usize = 10;
pub const VISIBLE_CPS: usize = 8;

pub const STATUS_RECT: Rect = Rect::from_xywh(14, 608, 932, 26);

/// Reserved root `NID_APP_CTL` (`id=1`) semantic command controller rect in the window
/// titlebar band (strictly in-bounds, disjoint from close/minimize buttons and Row 1).
pub const APP_CTL_RECT: Rect = Rect::from_xywh(14, 4, 860, 24);

/// Non-overlapping pane header strips (`y = 114..138`) used for `ScrollArea` parent nodes
/// across all 5 tabs so every semantic node rect stays strictly pairwise disjoint.
pub const LEFT_PANE_HDR: Rect = Rect::from_xywh(16, 114, 408, 24);
pub const RIGHT_PANE_HDR: Rect = Rect::from_xywh(438, 114, 506, 24);
pub const DAG_LEFT_HDR: Rect = Rect::from_xywh(16, 114, 590, 24);
pub const DAG_RIGHT_HDR: Rect = Rect::from_xywh(620, 114, 324, 24);

// Row 1 (y = 38..68): 5 Workspace Tabs + Herdr Fleet Summary Pills + Quick Save/UltraWork
pub const fn nav_tab_rect(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(14, 38, 102, 30),
        1 => Rect::from_xywh(120, 38, 114, 30),
        2 => Rect::from_xywh(238, 38, 108, 30),
        3 => Rect::from_xywh(350, 38, 112, 30),
        _ => Rect::from_xywh(466, 38, 118, 30),
    }
}
pub const fn stat_fleet_pill() -> Rect {
    Rect::from_xywh(594, 38, 128, 30)
}
pub const fn stat_budget_pill() -> Rect {
    Rect::from_xywh(728, 38, 112, 30)
}
pub const fn btn_quick_save() -> Rect {
    Rect::from_xywh(846, 38, 100, 30)
}

// Row 2 (y = 74..104): Contextual Action Toolbar + Input Bar
pub const fn action_btn(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(14, 74, 104, 30),
        1 => Rect::from_xywh(124, 74, 104, 30),
        2 => Rect::from_xywh(234, 74, 104, 30),
        3 => Rect::from_xywh(344, 74, 104, 30),
        _ => Rect::from_xywh(454, 74, 96, 30),
    }
}
pub const fn input_bar_rect() -> Rect {
    Rect::from_xywh(558, 74, 294, 30)
}
pub const fn btn_input_submit() -> Rect {
    Rect::from_xywh(858, 74, 88, 30)
}

// Main Split Workspace (y = 112..600, h = 488)
pub const LEFT_MAIN: Rect = Rect::from_xywh(14, 112, 412, 488);
pub const RIGHT_MAIN: Rect = Rect::from_xywh(436, 112, 510, 488);

// Tab 0 (Cockpit): 8 lane cards on left (y = 142..594, h=53 each, 3px gap)
pub const fn lane_card_rect(i: usize) -> Rect {
    Rect::from_xywh(22, 142 + (i as i32) * 56, 396, 52)
}
pub const fn lane_detail_card() -> Rect {
    Rect::from_xywh(444, 142, 494, 110)
}
pub const fn lane_terminal_rect() -> Rect {
    Rect::from_xywh(444, 260, 494, 292)
}
pub const fn lane_footer_btn(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(444, 560, 158, 30),
        1 => Rect::from_xywh(610, 560, 160, 30),
        _ => Rect::from_xywh(778, 560, 160, 30),
    }
}

// Tab 1 (UltraWork DAG): Visual DAG Canvas on top-left/wide, Task Inspector on right
pub const DAG_CANVAS_RECT: Rect = Rect::from_xywh(14, 112, 594, 488);
pub const DAG_RIGHT_RECT: Rect = Rect::from_xywh(618, 112, 328, 488);

pub const fn dag_task_card_rect(i: usize) -> Rect {
    // 2 columns x 4 rows inside DAG_CANVAS_RECT (stage-ordered cards with arrow gutters)
    let col = (i % 2) as i32;
    let row = (i / 2) as i32;
    Rect::from_xywh(26 + col * 290, 146 + row * 108, 276, 94)
}
pub const fn dag_inspector_panel() -> Rect {
    Rect::from_xywh(626, 146, 312, 398)
}
pub const fn dag_footer_btn(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(626, 556, 152, 32),
        _ => Rect::from_xywh(786, 556, 152, 32),
    }
}

// Tab 2 (AgentBus): Peer Roster on left + Message Stream on right
pub const fn bus_status_card() -> Rect {
    Rect::from_xywh(22, 144, 396, 128)
}
pub const fn bus_peer_btn(i: usize) -> Rect {
    Rect::from_xywh(22, 282 + (i as i32) * 38, 396, 34)
}
pub const fn bus_msg_row(i: usize) -> Rect {
    Rect::from_xywh(444, 144 + (i as i32) * 40, 494, 36)
}
pub const fn bus_footer_btn(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(444, 556, 158, 32),
        1 => Rect::from_xywh(610, 556, 160, 32),
        _ => Rect::from_xywh(778, 556, 160, 32),
    }
}

// Tab 3 (Diff Review): File list on left + Syntax Diff & Inline Notes on right
pub const fn diff_file_rect(i: usize) -> Rect {
    Rect::from_xywh(22, 146 + (i as i32) * 66, 396, 60)
}
pub const fn diff_review_summary() -> Rect {
    Rect::from_xywh(22, 422, 396, 166)
}
pub const fn diff_line_rect(i: usize) -> Rect {
    Rect::from_xywh(444, 146 + (i as i32) * 39, 494, 35)
}
pub const fn diff_footer_btn(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(444, 554, 158, 34),
        1 => Rect::from_xywh(610, 554, 160, 34),
        _ => Rect::from_xywh(778, 554, 160, 34),
    }
}

// Tab 4 (TimeMachine): Checkpoint Timeline on left + Tier 1/2 Inspector on right
pub const fn cp_row_rect(i: usize) -> Rect {
    Rect::from_xywh(22, 146 + (i as i32) * 54, 396, 50)
}
pub const fn tm_detail_card() -> Rect {
    Rect::from_xywh(444, 146, 494, 240)
}
pub const fn tm_tier2_card() -> Rect {
    Rect::from_xywh(444, 396, 494, 148)
}
pub const fn tm_footer_btn(i: usize) -> Rect {
    match i {
        0 => Rect::from_xywh(444, 554, 158, 34),
        1 => Rect::from_xywh(610, 554, 160, 34),
        _ => Rect::from_xywh(778, 554, 160, 34),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTarget {
    NavTab(usize),
    QuickSave,
    ActionBtn(usize),
    InputBar,
    InputSubmit,
    LaneCard(usize),
    LaneFooter(usize),
    DagTaskCard(usize),
    DagFooter(usize),
    BusPeer(usize),
    BusFooter(usize),
    DiffFile(usize),
    DiffLine(usize),
    DiffFooter(usize),
    CpRow(usize),
    TmFooter(usize),
}

pub fn hit_ui(
    x: i32,
    y: i32,
    tab: WorkspaceTab,
    lane_n: usize,
    task_n: usize,
    peer_n: usize,
    diff_file_n: usize,
    diff_line_n: usize,
    cp_n: usize,
) -> Option<UiTarget> {
    for i in 0..5 {
        if nav_tab_rect(i).contains_point(x, y) {
            return Some(UiTarget::NavTab(i));
        }
    }
    if btn_quick_save().contains_point(x, y) {
        return Some(UiTarget::QuickSave);
    }
    for i in 0..5 {
        if action_btn(i).contains_point(x, y) {
            return Some(UiTarget::ActionBtn(i));
        }
    }
    if input_bar_rect().contains_point(x, y) {
        return Some(UiTarget::InputBar);
    }
    if btn_input_submit().contains_point(x, y) {
        return Some(UiTarget::InputSubmit);
    }

    match tab {
        WorkspaceTab::Cockpit => {
            for i in 0..lane_n.min(VISIBLE_LANES) {
                if lane_card_rect(i).contains_point(x, y) {
                    return Some(UiTarget::LaneCard(i));
                }
            }
            for i in 0..3 {
                if lane_footer_btn(i).contains_point(x, y) {
                    return Some(UiTarget::LaneFooter(i));
                }
            }
        }
        WorkspaceTab::UltraWork => {
            for i in 0..task_n.min(VISIBLE_TASKS) {
                if dag_task_card_rect(i).contains_point(x, y) {
                    return Some(UiTarget::DagTaskCard(i));
                }
            }
            for i in 0..2 {
                if dag_footer_btn(i).contains_point(x, y) {
                    return Some(UiTarget::DagFooter(i));
                }
            }
        }
        WorkspaceTab::AgentBus => {
            for i in 0..peer_n.min(8) {
                if bus_peer_btn(i).contains_point(x, y) {
                    return Some(UiTarget::BusPeer(i));
                }
            }
            for i in 0..3 {
                if bus_footer_btn(i).contains_point(x, y) {
                    return Some(UiTarget::BusFooter(i));
                }
            }
        }
        WorkspaceTab::DiffReview => {
            for i in 0..diff_file_n.min(VISIBLE_DIFF_FILES) {
                if diff_file_rect(i).contains_point(x, y) {
                    return Some(UiTarget::DiffFile(i));
                }
            }
            for i in 0..diff_line_n.min(VISIBLE_DIFF_LINES) {
                if diff_line_rect(i).contains_point(x, y) {
                    return Some(UiTarget::DiffLine(i));
                }
            }
            for i in 0..3 {
                if diff_footer_btn(i).contains_point(x, y) {
                    return Some(UiTarget::DiffFooter(i));
                }
            }
        }
        WorkspaceTab::TimeMachine => {
            for i in 0..cp_n.min(VISIBLE_CPS) {
                if cp_row_rect(i).contains_point(x, y) {
                    return Some(UiTarget::CpRow(i));
                }
            }
            for i in 0..3 {
                if tm_footer_btn(i).contains_point(x, y) {
                    return Some(UiTarget::TmFooter(i));
                }
            }
        }
    }
    None
}
