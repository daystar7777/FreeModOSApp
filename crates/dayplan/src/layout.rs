//! Pure layout geometry and pointer hit-testing for DayPlan (820x560 window at 90,55).
//! Compiles on both host (`cargo test`) and `target_os = "none"` so all hit rects are unit-tested.

use gui_core::Rect;

use crate::engine::{Category, IcsScope, PlannerState, PomodoroPreset, TaskFilter, ViewTab};

pub const WIN_X: i32 = 90;
pub const WIN_Y: i32 = 55;
pub const WIDTH: u32 = 820;
pub const HEIGHT: u32 = 560;

pub const TASK_VISIBLE_ROWS: usize = 6;
pub const FOCUS_PICKER_ROWS: usize = 4;
pub const ICS_PREVIEW_LINES: usize = 21;

// Reserved titlebar App Controller (y: 4..28)
pub const APP_CTL_RECT: Rect = Rect::from_xywh(8, 4, 220, 24);

// Top header bar (y: 32..76)
pub const HEADER_BAR: Rect = Rect::new(1, 32, 819, 76);
pub const BTN_TODAY_TOP: Rect = Rect::from_xywh(686, 41, 56, 26);
pub const BTN_EXPORT_TOP: Rect = Rect::from_xywh(748, 41, 60, 26);

pub const fn tab_rect(tab: ViewTab) -> Rect {
    match tab {
        ViewTab::Planner => Rect::from_xywh(388, 41, 88, 26),
        ViewTab::Focus => Rect::from_xywh(482, 41, 88, 26),
        ViewTab::Export => Rect::from_xywh(576, 41, 100, 26),
    }
}

// Bottom status bar (y: 530..559)
pub const STATUS_BAR: Rect = Rect::new(1, 530, 819, 559);

// === Tab 1: Planner ===
pub const CAL_CARD: Rect = Rect::from_xywh(12, 80, 288, 262);
pub const CAL_PREV_BTN: Rect = Rect::from_xywh(20, 88, 26, 24);
pub const CAL_NEXT_BTN: Rect = Rect::from_xywh(210, 88, 26, 24);
pub const CAL_TODAY_BTN: Rect = Rect::from_xywh(242, 88, 50, 24);

pub const fn cal_cell_rect(index: usize) -> Rect {
    let row = (index / 7) as i32;
    let col = (index % 7) as i32;
    Rect::from_xywh(21 + col * 39, 138 + row * 33, 36, 30)
}

pub const MINI_POMO_CARD: Rect = Rect::from_xywh(12, 350, 288, 176);
pub const MINI_POMO_START: Rect = Rect::from_xywh(22, 472, 92, 30);
pub const MINI_POMO_RESET: Rect = Rect::from_xywh(120, 472, 56, 30);
pub const MINI_POMO_SKIP: Rect = Rect::from_xywh(182, 472, 50, 30);
pub const MINI_POMO_FULL: Rect = Rect::from_xywh(238, 472, 52, 30);

pub const AGENDA_CARD: Rect = Rect::from_xywh(310, 80, 498, 446);
pub const TASK_LIST_AREA: Rect = Rect::from_xywh(316, 190, 488, 274);

pub const fn filter_rect(f: TaskFilter) -> Rect {
    match f {
        TaskFilter::All => Rect::from_xywh(604, 90, 42, 22),
        TaskFilter::Open => Rect::from_xywh(650, 90, 48, 22),
        TaskFilter::High => Rect::from_xywh(702, 90, 46, 22),
        TaskFilter::Done => Rect::from_xywh(752, 90, 48, 22),
    }
}

pub const QUICK_INPUT_RECT: Rect = Rect::from_xywh(320, 130, 286, 28);
pub const QUICK_TIME_BTN: Rect = Rect::from_xywh(612, 130, 58, 28);
pub const QUICK_PRIO_BTN: Rect = Rect::from_xywh(676, 130, 54, 28);
pub const QUICK_ADD_BTN: Rect = Rect::from_xywh(736, 130, 62, 28);

pub const fn draft_cat_rect(cat: Category) -> Rect {
    let idx = match cat {
        Category::Work => 0,
        Category::Dev => 1,
        Category::Study => 2,
        Category::Life => 3,
    };
    Rect::from_xywh(356 + idx * 58, 164, 52, 20)
}

pub const fn task_row_rect(vis_idx: usize) -> Rect {
    Rect::from_xywh(320, 192 + (vis_idx as i32) * 45, 478, 41)
}

pub const fn task_check_rect(vis_idx: usize) -> Rect {
    let r = task_row_rect(vis_idx);
    Rect::from_xywh(r.left + 10, r.top + 10, 22, 22)
}

pub const fn task_prio_rect(vis_idx: usize) -> Rect {
    let r = task_row_rect(vis_idx);
    Rect::from_xywh(r.left + 370, r.top + 9, 44, 23)
}

pub const fn task_focus_rect(vis_idx: usize) -> Rect {
    let r = task_row_rect(vis_idx);
    Rect::from_xywh(r.left + 418, r.top + 9, 26, 23)
}

pub const fn task_delete_rect(vis_idx: usize) -> Rect {
    let r = task_row_rect(vis_idx);
    Rect::from_xywh(r.left + 448, r.top + 9, 24, 23)
}

pub const DETAIL_CARD: Rect = Rect::from_xywh(320, 470, 478, 48);
pub const DETAIL_DEC_DUR: Rect = Rect::from_xywh(328, 493, 46, 20);
pub const DETAIL_INC_DUR: Rect = Rect::from_xywh(378, 493, 46, 20);
pub const DETAIL_TAG_BTN: Rect = Rect::from_xywh(430, 493, 62, 20);
pub const DETAIL_TIME_BTN: Rect = Rect::from_xywh(498, 493, 62, 20);
pub const DETAIL_NEXT_DAY: Rect = Rect::from_xywh(566, 493, 76, 20);
pub const DETAIL_FOCUS_BTN: Rect = Rect::from_xywh(648, 493, 88, 20);
pub const DETAIL_TOGGLE_BTN: Rect = Rect::from_xywh(742, 493, 50, 20);

// === Tab 2: Focus Studio ===
pub const FOCUS_LEFT_CARD: Rect = Rect::from_xywh(12, 80, 448, 446);
pub const FOCUS_PHASE_FOCUS: Rect = Rect::from_xywh(28, 94, 132, 28);
pub const FOCUS_PHASE_SHORT: Rect = Rect::from_xywh(168, 94, 136, 28);
pub const FOCUS_PHASE_LONG: Rect = Rect::from_xywh(312, 94, 132, 28);

pub const FOCUS_RING_CX: i32 = 236;
pub const FOCUS_RING_CY: i32 = 248;
pub const FOCUS_RING_R_OUTER: i32 = 100;
pub const FOCUS_RING_R_INNER: i32 = 86;

pub const FOCUS_START_BTN: Rect = Rect::from_xywh(32, 374, 140, 34);
pub const FOCUS_RESET_BTN: Rect = Rect::from_xywh(180, 374, 80, 34);
pub const FOCUS_SKIP_BTN: Rect = Rect::from_xywh(268, 374, 72, 34);
pub const FOCUS_MINUS5_BTN: Rect = Rect::from_xywh(348, 374, 44, 34);
pub const FOCUS_PLUS5_BTN: Rect = Rect::from_xywh(398, 374, 44, 34);

pub const fn focus_preset_rect(preset: PomodoroPreset) -> Rect {
    let idx = match preset {
        PomodoroPreset::Classic => 0,
        PomodoroPreset::Deep => 1,
        PomodoroPreset::Sprint => 2,
    };
    Rect::from_xywh(32 + idx * 140, 426, 132, 28)
}

pub const FOCUS_ACTIVE_CARD: Rect = Rect::from_xywh(470, 80, 338, 136);
pub const FOCUS_MARK_DONE_BTN: Rect = Rect::from_xywh(484, 178, 138, 26);
pub const FOCUS_LOG_POM_BTN: Rect = Rect::from_xywh(630, 178, 104, 26);

pub const FOCUS_PICKER_CARD: Rect = Rect::from_xywh(470, 224, 338, 176);
pub const fn focus_picker_row(i: usize) -> Rect {
    Rect::from_xywh(482, 256 + (i as i32) * 34, 314, 30)
}

pub const FOCUS_STATS_CARD: Rect = Rect::from_xywh(470, 408, 338, 118);

// === Tab 3: Export .ICS ===
pub const EXPORT_LEFT_CARD: Rect = Rect::from_xywh(12, 80, 272, 446);
pub const fn export_scope_rect(scope: IcsScope) -> Rect {
    let idx = match scope {
        IcsScope::All => 0,
        IcsScope::CurrentMonth => 1,
        IcsScope::SelectedDay => 2,
    };
    Rect::from_xywh(24, 110 + idx * 32, 248, 26)
}
pub const EXPORT_OPT_VEVENT: Rect = Rect::from_xywh(24, 224, 248, 24);
pub const EXPORT_OPT_VTODO: Rect = Rect::from_xywh(24, 252, 248, 24);
pub const EXPORT_OPT_DONE: Rect = Rect::from_xywh(24, 280, 248, 24);

pub const EXPORT_WRITE_BTN: Rect = Rect::from_xywh(24, 356, 248, 30);
pub const EXPORT_COPY_BTN: Rect = Rect::from_xywh(24, 392, 248, 28);
pub const EXPORT_SAVE_BTN: Rect = Rect::from_xywh(24, 426, 120, 26);
pub const EXPORT_RESET_BTN: Rect = Rect::from_xywh(152, 426, 120, 26);

pub const EXPORT_PREVIEW_CARD: Rect = Rect::from_xywh(294, 80, 514, 446);
pub const EXPORT_SCROLL_UP: Rect = Rect::from_xywh(714, 88, 40, 24);
pub const EXPORT_SCROLL_DOWN: Rect = Rect::from_xywh(758, 88, 40, 24);
pub const EXPORT_CODE_VIEW: Rect = Rect::from_xywh(304, 120, 494, 376);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Tab(ViewTab),
    TopToday,
    TopExport,

    // Planner: Calendar
    CalPrev,
    CalNext,
    CalToday,
    CalDay(usize),

    // Planner: Mini Pomodoro
    PomoToggle,
    PomoReset,
    PomoSkip,
    PomoOpenFull,

    // Planner: Agenda & Quick-add
    Filter(TaskFilter),
    QuickInput,
    QuickTime,
    QuickPrio,
    QuickAdd,
    DraftCategory(Category),
    TaskCheck(u32),
    TaskPrio(u32),
    TaskFocus(u32),
    TaskDelete(u32),
    TaskSelect(u32),

    // Planner: Selected task detail strip
    DetailDecDur,
    DetailIncDur,
    DetailTag,
    DetailTime,
    DetailNextDay,
    DetailFocus,
    DetailToggle,

    // Focus tab
    FocusPhase(u8),
    FocusMinus5,
    FocusPlus5,
    FocusPreset(PomodoroPreset),
    FocusMarkDone,
    FocusLogPom,
    FocusPickTask(u32),

    // Export tab
    ExportScope(IcsScope),
    ExportToggleVevent,
    ExportToggleVtodo,
    ExportToggleDone,
    ExportWriteFile,
    ExportCopyClip,
    ExportSaveNow,
    ExportResetSample,
    ExportScrollUp,
    ExportScrollDown,
}

pub fn hit_test(x: i32, y: i32, state: &PlannerState) -> Option<Hit> {
    // Top bar
    for tab in ViewTab::ALL {
        if tab_rect(tab).contains_point(x, y) {
            return Some(Hit::Tab(tab));
        }
    }
    if BTN_TODAY_TOP.contains_point(x, y) {
        return Some(Hit::TopToday);
    }
    if BTN_EXPORT_TOP.contains_point(x, y) {
        return Some(Hit::TopExport);
    }

    match state.tab {
        ViewTab::Planner => hit_test_planner(x, y, state),
        ViewTab::Focus => hit_test_focus(x, y, state),
        ViewTab::Export => hit_test_export(x, y),
    }
}

fn hit_test_planner(x: i32, y: i32, state: &PlannerState) -> Option<Hit> {
    if CAL_PREV_BTN.contains_point(x, y) {
        return Some(Hit::CalPrev);
    }
    if CAL_NEXT_BTN.contains_point(x, y) {
        return Some(Hit::CalNext);
    }
    if CAL_TODAY_BTN.contains_point(x, y) {
        return Some(Hit::CalToday);
    }
    for i in 0..42 {
        if cal_cell_rect(i).contains_point(x, y) {
            return Some(Hit::CalDay(i));
        }
    }

    if MINI_POMO_START.contains_point(x, y) {
        return Some(Hit::PomoToggle);
    }
    if MINI_POMO_RESET.contains_point(x, y) {
        return Some(Hit::PomoReset);
    }
    if MINI_POMO_SKIP.contains_point(x, y) {
        return Some(Hit::PomoSkip);
    }
    if MINI_POMO_FULL.contains_point(x, y) {
        return Some(Hit::PomoOpenFull);
    }

    for f in TaskFilter::ALL {
        if filter_rect(f).contains_point(x, y) {
            return Some(Hit::Filter(f));
        }
    }
    if QUICK_INPUT_RECT.contains_point(x, y) {
        return Some(Hit::QuickInput);
    }
    if QUICK_TIME_BTN.contains_point(x, y) {
        return Some(Hit::QuickTime);
    }
    if QUICK_PRIO_BTN.contains_point(x, y) {
        return Some(Hit::QuickPrio);
    }
    if QUICK_ADD_BTN.contains_point(x, y) {
        return Some(Hit::QuickAdd);
    }
    for cat in Category::ALL {
        if draft_cat_rect(cat).contains_point(x, y) {
            return Some(Hit::DraftCategory(cat));
        }
    }

    let vis = state.visible_task_indices();
    for (row_idx, &task_idx) in vis
        .iter()
        .skip(state.task_scroll)
        .take(TASK_VISIBLE_ROWS)
        .enumerate()
    {
        let id = state.tasks[task_idx].id;
        if task_check_rect(row_idx).contains_point(x, y) {
            return Some(Hit::TaskCheck(id));
        }
        if task_prio_rect(row_idx).contains_point(x, y) {
            return Some(Hit::TaskPrio(id));
        }
        if task_focus_rect(row_idx).contains_point(x, y) {
            return Some(Hit::TaskFocus(id));
        }
        if task_delete_rect(row_idx).contains_point(x, y) {
            return Some(Hit::TaskDelete(id));
        }
        if task_row_rect(row_idx).contains_point(x, y) {
            return Some(Hit::TaskSelect(id));
        }
    }

    if state.selected_task_id.is_some() {
        if DETAIL_DEC_DUR.contains_point(x, y) {
            return Some(Hit::DetailDecDur);
        }
        if DETAIL_INC_DUR.contains_point(x, y) {
            return Some(Hit::DetailIncDur);
        }
        if DETAIL_TAG_BTN.contains_point(x, y) {
            return Some(Hit::DetailTag);
        }
        if DETAIL_TIME_BTN.contains_point(x, y) {
            return Some(Hit::DetailTime);
        }
        if DETAIL_NEXT_DAY.contains_point(x, y) {
            return Some(Hit::DetailNextDay);
        }
        if DETAIL_FOCUS_BTN.contains_point(x, y) {
            return Some(Hit::DetailFocus);
        }
        if DETAIL_TOGGLE_BTN.contains_point(x, y) {
            return Some(Hit::DetailToggle);
        }
    }
    None
}

fn hit_test_focus(x: i32, y: i32, state: &PlannerState) -> Option<Hit> {
    if FOCUS_PHASE_FOCUS.contains_point(x, y) {
        return Some(Hit::FocusPhase(0));
    }
    if FOCUS_PHASE_SHORT.contains_point(x, y) {
        return Some(Hit::FocusPhase(1));
    }
    if FOCUS_PHASE_LONG.contains_point(x, y) {
        return Some(Hit::FocusPhase(2));
    }
    if FOCUS_START_BTN.contains_point(x, y) {
        return Some(Hit::PomoToggle);
    }
    if FOCUS_RESET_BTN.contains_point(x, y) {
        return Some(Hit::PomoReset);
    }
    if FOCUS_SKIP_BTN.contains_point(x, y) {
        return Some(Hit::PomoSkip);
    }
    if FOCUS_MINUS5_BTN.contains_point(x, y) {
        return Some(Hit::FocusMinus5);
    }
    if FOCUS_PLUS5_BTN.contains_point(x, y) {
        return Some(Hit::FocusPlus5);
    }
    for preset in PomodoroPreset::ALL {
        if focus_preset_rect(preset).contains_point(x, y) {
            return Some(Hit::FocusPreset(preset));
        }
    }
    if FOCUS_MARK_DONE_BTN.contains_point(x, y) {
        return Some(Hit::FocusMarkDone);
    }
    if FOCUS_LOG_POM_BTN.contains_point(x, y) {
        return Some(Hit::FocusLogPom);
    }
    let picker = state.focus_picker_indices();
    for (row_idx, &task_idx) in picker.iter().take(FOCUS_PICKER_ROWS).enumerate() {
        if focus_picker_row(row_idx).contains_point(x, y) {
            return Some(Hit::FocusPickTask(state.tasks[task_idx].id));
        }
    }
    None
}

fn hit_test_export(x: i32, y: i32) -> Option<Hit> {
    for scope in IcsScope::ALL {
        if export_scope_rect(scope).contains_point(x, y) {
            return Some(Hit::ExportScope(scope));
        }
    }
    if EXPORT_OPT_VEVENT.contains_point(x, y) {
        return Some(Hit::ExportToggleVevent);
    }
    if EXPORT_OPT_VTODO.contains_point(x, y) {
        return Some(Hit::ExportToggleVtodo);
    }
    if EXPORT_OPT_DONE.contains_point(x, y) {
        return Some(Hit::ExportToggleDone);
    }
    if EXPORT_WRITE_BTN.contains_point(x, y) {
        return Some(Hit::ExportWriteFile);
    }
    if EXPORT_COPY_BTN.contains_point(x, y) {
        return Some(Hit::ExportCopyClip);
    }
    if EXPORT_SAVE_BTN.contains_point(x, y) {
        return Some(Hit::ExportSaveNow);
    }
    if EXPORT_RESET_BTN.contains_point(x, y) {
        return Some(Hit::ExportResetSample);
    }
    if EXPORT_SCROLL_UP.contains_point(x, y) {
        return Some(Hit::ExportScrollUp);
    }
    if EXPORT_SCROLL_DOWN.contains_point(x, y) {
        return Some(Hit::ExportScrollDown);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::DEFAULT_TODAY;

    #[test]
    fn layout_bounds_fit_inside_window_without_overlap() {
        let win = Rect::from_xywh(0, 0, WIDTH as i32, HEIGHT as i32);
        assert!(win.left + WIN_X + WIDTH as i32 <= 1024);
        assert!(win.top + WIN_Y + HEIGHT as i32 <= 768);
        assert!(!CAL_CARD.overlaps_or_touches(AGENDA_CARD));
        assert!(!CAL_CARD.overlaps_or_touches(MINI_POMO_CARD));
        assert!(!FOCUS_LEFT_CARD.overlaps_or_touches(FOCUS_ACTIVE_CARD));
        assert!(!EXPORT_LEFT_CARD.overlaps_or_touches(EXPORT_PREVIEW_CARD));

        // Verify all 42 calendar cells fit cleanly inside CAL_CARD
        for i in 0..42 {
            let c = cal_cell_rect(i);
            assert!(c.left >= CAL_CARD.left && c.right <= CAL_CARD.right);
            assert!(c.top >= CAL_CARD.top && c.bottom <= CAL_CARD.bottom);
        }

        // Verify all 6 visible task rows fit inside AGENDA_CARD and above DETAIL_CARD
        for i in 0..TASK_VISIBLE_ROWS {
            let r = task_row_rect(i);
            assert!(r.right <= AGENDA_CARD.right);
            assert!(r.bottom < DETAIL_CARD.top);
        }
    }

    #[test]
    fn hit_test_matches_tabs_calendar_tasks_and_focus_controls() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);

        // Focus tab center hit test (also matches interact_click verification coordinate)
        let ft = tab_rect(ViewTab::Focus);
        let cx = (ft.left + ft.right) / 2;
        let cy = (ft.top + ft.bottom) / 2;
        assert_eq!(hit_test(cx, cy, &st), Some(Hit::Tab(ViewTab::Focus)));
        assert_eq!((WIN_X + cx, WIN_Y + cy), (616, 109));

        // Calendar cell 0 and 41
        let c0 = cal_cell_rect(0);
        assert_eq!(hit_test(c0.left + 5, c0.top + 5, &st), Some(Hit::CalDay(0)));
        let c41 = cal_cell_rect(41);
        assert_eq!(hit_test(c41.left + 5, c41.top + 5, &st), Some(Hit::CalDay(41)));

        // Task row 0 checkbox & priority & delete
        let first_id = st.tasks[st.visible_task_indices()[0]].id;
        let chk = task_check_rect(0);
        assert_eq!(hit_test(chk.left + 4, chk.top + 4, &st), Some(Hit::TaskCheck(first_id)));
        let del = task_delete_rect(0);
        assert_eq!(hit_test(del.left + 4, del.top + 4, &st), Some(Hit::TaskDelete(first_id)));

        // Switch to Focus tab and hit-test Start button
        st.tab = ViewTab::Focus;
        assert_eq!(
            hit_test(FOCUS_START_BTN.left + 10, FOCUS_START_BTN.top + 10, &st),
            Some(Hit::PomoToggle)
        );

        // Switch to Export tab and hit-test Export button
        st.tab = ViewTab::Export;
        assert_eq!(
            hit_test(EXPORT_WRITE_BTN.left + 10, EXPORT_WRITE_BTN.top + 10, &st),
            Some(Hit::ExportWriteFile)
        );
    }
}
