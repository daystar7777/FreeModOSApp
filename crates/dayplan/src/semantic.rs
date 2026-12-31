//! OS-Native Semantic Control v3 tree builder, declarative `COMMANDS` schema,
//! and direct `OP_SEMANTIC_ACT` handler for DayPlan.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::{format, string::String, vec::Vec};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, sanitize_utf8,
    verb_eq, CommandSpec, Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_INVOKE,
    CAP_SELECT, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::{
    engine::{
        days_in_month, format_hhmm, month_grid, month_name, month_short, next_time_slot,
        truncate_chars, Category, Date, IcsScope, PlannerState, PomodoroPhase, PomodoroPreset,
        Priority, TaskFilter, ViewTab, MAX_TITLE_LEN,
    },
    layout::{self, FOCUS_PICKER_ROWS, ICS_PREVIEW_LINES, TASK_VISIBLE_ROWS},
};

// === Globally Unique, Stable Semantic Node IDs (`NID_APP_CTL = 1` reserved) ===
// 10..19: Top Header Navigation & Global Actions
pub const ID_TAB_PLANNER: u32 = 10;
pub const ID_TAB_FOCUS: u32 = 11;
pub const ID_TAB_EXPORT: u32 = 12;
pub const ID_BTN_TOP_TODAY: u32 = 13;
pub const ID_BTN_TOP_EXPORT: u32 = 14;

// 20..29: Calendar & Mini-Pomodoro Controls (Planner tab)
pub const ID_CAL_PREV: u32 = 20;
pub const ID_CAL_NEXT: u32 = 21;
pub const ID_CAL_TODAY: u32 = 22;
pub const ID_MINI_POMO_TOGGLE: u32 = 23;
pub const ID_MINI_POMO_RESET: u32 = 24;
pub const ID_MINI_POMO_SKIP: u32 = 25;
pub const ID_MINI_POMO_FULL: u32 = 26;

// 30..49: Planner Filters, Quick-Add, Categories & Detail Bar
pub const ID_FILTER_ALL: u32 = 30;
pub const ID_FILTER_OPEN: u32 = 31;
pub const ID_FILTER_HIGH: u32 = 32;
pub const ID_FILTER_DONE: u32 = 33;
pub const ID_QUICK_TIME: u32 = 34;
pub const ID_QUICK_PRIO: u32 = 35;
pub const ID_QUICK_ADD: u32 = 36;
pub const ID_CAT_WORK: u32 = 37;
pub const ID_CAT_DEV: u32 = 38;
pub const ID_CAT_STUDY: u32 = 39;
pub const ID_CAT_LIFE: u32 = 40;
pub const ID_DETAIL_DEC_DUR: u32 = 41;
pub const ID_DETAIL_INC_DUR: u32 = 42;
pub const ID_DETAIL_TAG: u32 = 43;
pub const ID_DETAIL_TIME: u32 = 44;
pub const ID_DETAIL_NEXT_DAY: u32 = 45;
pub const ID_DETAIL_FOCUS: u32 = 46;
pub const ID_DETAIL_TOGGLE: u32 = 47;

// 50..74: Focus Studio & Export Studio Controls
pub const ID_FOCUS_PHASE_FOCUS: u32 = 50;
pub const ID_FOCUS_PHASE_SHORT: u32 = 51;
pub const ID_FOCUS_PHASE_LONG: u32 = 52;
pub const ID_FOCUS_TOGGLE: u32 = 53;
pub const ID_FOCUS_RESET: u32 = 54;
pub const ID_FOCUS_SKIP: u32 = 55;
pub const ID_FOCUS_MINUS5: u32 = 56;
pub const ID_FOCUS_PLUS5: u32 = 57;
pub const ID_FOCUS_PRESET_CLASSIC: u32 = 58;
pub const ID_FOCUS_PRESET_DEEP: u32 = 59;
pub const ID_FOCUS_PRESET_SPRINT: u32 = 60;
pub const ID_FOCUS_MARK_DONE: u32 = 61;
pub const ID_FOCUS_LOG_POM: u32 = 62;

pub const ID_EXP_SCOPE_ALL: u32 = 63;
pub const ID_EXP_SCOPE_MONTH: u32 = 64;
pub const ID_EXP_SCOPE_DAY: u32 = 65;
pub const ID_EXP_OPT_VEVENT: u32 = 66;
pub const ID_EXP_OPT_VTODO: u32 = 67;
pub const ID_EXP_OPT_DONE: u32 = 68;
pub const ID_EXP_WRITE: u32 = 69;
pub const ID_EXP_COPY: u32 = 70;
pub const ID_EXP_SAVE: u32 = 71;
pub const ID_EXP_RESET: u32 = 72;
pub const ID_EXP_SCROLL_UP: u32 = 73;
pub const ID_EXP_SCROLL_DOWN: u32 = 74;

// 75..79: Textboxes, Documents, & ScrollArea Containers
pub const ID_QUICK_INPUT: u32 = 75;
pub const ID_EXP_PREVIEW_DOC: u32 = 76;
pub const ID_TASK_SCROLL: u32 = 77;
pub const ID_FOCUS_PICK_SCROLL: u32 = 78;

// 80..119: Visible Task Rows & Focus Picker Rows
pub const ID_TASK_ROW_BASE: u32 = 80; // 80..=85
pub const ID_TASK_CHECK_BASE: u32 = 86; // 86..=91
pub const ID_TASK_PRIO_BASE: u32 = 92; // 92..=97
pub const ID_TASK_DEL_BASE: u32 = 98; // 98..=103
pub const ID_FOCUS_PICK_BASE: u32 = 110; // 110..=113

// 120..139: Output / Readout / Slider / Status Nodes
pub const ID_OUT_HEADER_DATE: u32 = 120;
pub const ID_OUT_CAL_MONTH: u32 = 121;
pub const ID_OUT_MINI_POMO: u32 = 122;
pub const ID_OUT_DAY_PROGRESS: u32 = 123;
pub const ID_OUT_SELECTED_TASK: u32 = 124;
pub const ID_OUT_FOCUS_CLOCK: u32 = 125; // Role::Slider (CAP_ADJUST | CAP_SET_VALUE)
pub const ID_OUT_FOCUS_ACTIVE: u32 = 126;
pub const ID_OUT_FOCUS_STATS: u32 = 127;
pub const ID_OUT_FOCUS_LOG: u32 = 128;
pub const ID_OUT_EXP_SUMMARY: u32 = 129;
pub const ID_OUT_EXP_FILES: u32 = 130;
pub const ID_OUT_STATUS: u32 = 139;

// 141..=171: In-Month Calendar Day Cells (`ID_CAL_DAY_BASE + day`)
pub const ID_CAL_DAY_BASE: u32 = 140;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<planner|focus|export>",
        summary: "Switch active DayPlan view tab",
    },
    CommandSpec {
        verb: "date",
        args: "<YYYY-MM-DD|today|prev|next|+N|-N>",
        summary: "Select calendar date or jump to Today",
    },
    CommandSpec {
        verb: "month",
        args: "<prev|next|+N|-N>",
        summary: "Navigate calendar month",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|open|high|done>",
        summary: "Filter day agenda task list",
    },
    CommandSpec {
        verb: "task.add",
        args: "<TITLE> [time=HH:MM] [prio=high|med|low] [cat=work|dev|study|life]",
        summary: "Add new task or timed event",
    },
    CommandSpec {
        verb: "task.select",
        args: "<idx|up|down>",
        summary: "Select visible task in agenda",
    },
    CommandSpec {
        verb: "task.toggle",
        args: "[idx]",
        summary: "Toggle task completion state",
    },
    CommandSpec {
        verb: "task.priority",
        args: "[high|med|low|next]",
        summary: "Cycle or set selected task priority",
    },
    CommandSpec {
        verb: "task.category",
        args: "[work|dev|study|life|next]",
        summary: "Cycle or set selected task tag",
    },
    CommandSpec {
        verb: "task.time",
        args: "[HH:MM|todo|next]",
        summary: "Cycle or set selected task start time",
    },
    CommandSpec {
        verb: "task.duration",
        args: "<+N|-N|=N|inc|dec>",
        summary: "Adjust selected task duration (15..360m)",
    },
    CommandSpec {
        verb: "task.reschedule",
        args: "[+N|YYYY-MM-DD]",
        summary: "Move selected task to next day or date",
    },
    CommandSpec {
        verb: "task.delete",
        args: "[idx]",
        summary: "Delete selected or indexed task",
    },
    CommandSpec {
        verb: "task.focus",
        args: "[idx] [open]",
        summary: "Link task to Pomodoro focus timer",
    },
    CommandSpec {
        verb: "task.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll task list viewport",
    },
    CommandSpec {
        verb: "draft.time",
        args: "[next|HH:MM|todo]",
        summary: "Cycle or set quick-add time slot",
    },
    CommandSpec {
        verb: "draft.priority",
        args: "[next|high|med|low]",
        summary: "Cycle or set quick-add priority",
    },
    CommandSpec {
        verb: "draft.category",
        args: "<work|dev|study|life>",
        summary: "Set quick-add category tag",
    },
    CommandSpec {
        verb: "pomo.toggle",
        args: "",
        summary: "Start or pause Pomodoro timer",
    },
    CommandSpec {
        verb: "pomo.reset",
        args: "",
        summary: "Reset Pomodoro timer to phase start",
    },
    CommandSpec {
        verb: "pomo.skip",
        args: "",
        summary: "Skip to next Pomodoro phase",
    },
    CommandSpec {
        verb: "pomo.phase",
        args: "<focus|short|long>",
        summary: "Select Pomodoro phase",
    },
    CommandSpec {
        verb: "pomo.preset",
        args: "<classic|deep|sprint>",
        summary: "Apply Pomodoro timer preset",
    },
    CommandSpec {
        verb: "pomo.duration",
        args: "<+N|-N|=N|inc|dec>",
        summary: "Adjust active Pomodoro phase minutes",
    },
    CommandSpec {
        verb: "pomo.log",
        args: "",
        summary: "Log +1 completed Pomodoro session",
    },
    CommandSpec {
        verb: "ics.scope",
        args: "<all|month|day>",
        summary: "Set RFC 5545 .ics export scope",
    },
    CommandSpec {
        verb: "ics.vevent",
        args: "<on|off|toggle>",
        summary: "Toggle VEVENT timed events in .ics",
    },
    CommandSpec {
        verb: "ics.vtodo",
        args: "<on|off|toggle>",
        summary: "Toggle VTODO checklist items in .ics",
    },
    CommandSpec {
        verb: "ics.done",
        args: "<on|off|toggle>",
        summary: "Toggle completed items in .ics",
    },
    CommandSpec {
        verb: "ics.scroll",
        args: "<up|down|top|bottom|+N|-N>",
        summary: "Scroll .ics preview viewport",
    },
    CommandSpec {
        verb: "export_ics",
        args: "",
        summary: "Export schedule.ics to appdata",
    },
    CommandSpec {
        verb: "copy_ics",
        args: "",
        summary: "Copy .ics calendar to clipboard",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save planner.txt state to appdata",
    },
    CommandSpec {
        verb: "reset_sample",
        args: "",
        summary: "Restore starter sample schedule",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available DayPlan commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh day schedule & timer status",
    },
];

/// Platform side effect requested after a semantic action mutates `PlannerState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SideEffect {
    None,
    SyncClock,
    ExportIcs,
    CopyIcs,
    SaveNow,
    RefreshFiles,
}

fn tab_slug(tab: ViewTab) -> &'static str {
    match tab {
        ViewTab::Planner => "planner",
        ViewTab::Focus => "focus",
        ViewTab::Export => "export",
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DayPlan.
pub fn schema_json(state: &PlannerState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("dayplan", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Builds a deterministic, bounded OS-native Semantic v3 Tree matching DayPlan's painted layout.
pub fn build_semantic_tree(state: &PlannerState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // === Reserved Root Command/Action Controller (`NID_APP_CTL = 1`) ===
    let (day_total, day_done, day_mins) = state.day_counts(state.selected_date);
    let ctl_summary = format!(
        "tab={} | {} | {}/{} done | {} {}",
        tab_slug(state.tab),
        state.selected_date.format_iso(),
        day_done,
        day_total,
        state.pomodoro.phase.short_label(),
        state.pomodoro.format_mmss(),
    );
    tree.app_control(layout::APP_CTL_RECT, "DayPlan Control", &ctl_summary);

    // === Shared Top Bar & Readout ===
    let hrs = day_mins / 60;
    let rem_m = day_mins % 60;
    let header_val = if hrs > 0 {
        format!(
            "{} | {} tasks, {} done, {}h {:02}m, {} pom",
            state.selected_date.format_header(),
            day_total,
            day_done,
            hrs,
            rem_m,
            state.pomodoro.completed_today
        )
    } else {
        format!(
            "{} | {} tasks, {} done, {}m, {} pom",
            state.selected_date.format_header(),
            day_total,
            day_done,
            rem_m,
            state.pomodoro.completed_today
        )
    };
    tree.label_val(
        ID_OUT_HEADER_DATE,
        Rect::new(14, 34, 380, 74),
        "Selected Date",
        &header_val,
    );

    tree.tab(
        ID_TAB_PLANNER,
        layout::tab_rect(ViewTab::Planner),
        "Planner",
        state.tab == ViewTab::Planner,
        false,
    );
    tree.tab(
        ID_TAB_FOCUS,
        layout::tab_rect(ViewTab::Focus),
        "Focus",
        state.tab == ViewTab::Focus,
        false,
    );
    tree.tab(
        ID_TAB_EXPORT,
        layout::tab_rect(ViewTab::Export),
        "Export .ICS",
        state.tab == ViewTab::Export,
        false,
    );
    tree.button(ID_BTN_TOP_TODAY, layout::BTN_TODAY_TOP, "Today", true, false);
    tree.button(
        ID_BTN_TOP_EXPORT,
        layout::BTN_EXPORT_TOP,
        "Save .ics",
        true,
        false,
    );

    match state.tab {
        ViewTab::Planner => build_planner_nodes(&mut tree, state),
        ViewTab::Focus => build_focus_nodes(&mut tree, state),
        ViewTab::Export => build_export_nodes(&mut tree, state),
    }

    // === Shared Status Bar Readout ===
    tree.label_val(ID_OUT_STATUS, layout::STATUS_BAR, "Status", &state.status);
    tree
}

fn build_planner_nodes(tree: &mut SemanticTree, state: &PlannerState) {
    // Calendar card controls & month readout
    tree.button(ID_CAL_PREV, layout::CAL_PREV_BTN, "Previous Month", true, false);
    tree.button(ID_CAL_NEXT, layout::CAL_NEXT_BTN, "Next Month", true, false);
    tree.button(
        ID_CAL_TODAY,
        layout::CAL_TODAY_BTN,
        "Calendar Today",
        true,
        false,
    );
    let month_val = format!(
        "{} {} (Selected: {})",
        month_name(state.view_month),
        state.view_year,
        state.selected_date.format_iso()
    );
    tree.label_val(
        ID_OUT_CAL_MONTH,
        Rect::new(50, 88, 206, 112),
        "Calendar Month",
        &month_val,
    );

    // Mini Pomodoro card
    let pomo_state_str = if state.pomodoro.running {
        "RUNNING"
    } else if state.pomodoro.progress_permille() > 0 {
        "PAUSED"
    } else {
        "READY"
    };
    let mini_pomo_val = format!(
        "{} {} ({}) | {} | {} done {}m",
        state.pomodoro.phase.short_label(),
        state.pomodoro.format_mmss(),
        pomo_state_str,
        truncate_chars(state.active_focus_title(), 40),
        state.pomodoro.completed_today,
        state.pomodoro.focus_minutes_today
    );
    tree.label_val(
        ID_OUT_MINI_POMO,
        Rect::from_xywh(22, 358, 268, 104),
        "Pomodoro Timer",
        &mini_pomo_val,
    );
    tree.button(
        ID_MINI_POMO_TOGGLE,
        layout::MINI_POMO_START,
        if state.pomodoro.running {
            "Pause Pomodoro"
        } else {
            "Start Pomodoro"
        },
        true,
        state.pomodoro.running,
    );
    tree.button(
        ID_MINI_POMO_RESET,
        layout::MINI_POMO_RESET,
        "Reset Pomodoro",
        true,
        false,
    );
    tree.button(
        ID_MINI_POMO_SKIP,
        layout::MINI_POMO_SKIP,
        "Skip Phase",
        true,
        false,
    );
    tree.button(
        ID_MINI_POMO_FULL,
        layout::MINI_POMO_FULL,
        "Open Focus Studio",
        true,
        false,
    );

    // Agenda header readout & filter buttons
    let vis = state.visible_task_indices();
    let (total, done, _) = state.day_counts(state.selected_date);
    let pct = if total > 0 { (done * 100) / total } else { 0 };
    let prog_val = format!(
        "{}: {}/{} done ({}%) | Filter: {} ({} shown)",
        state.selected_date.format_day_title(),
        done,
        total,
        pct,
        state.filter.label(),
        vis.len()
    );
    tree.label_val(
        ID_OUT_DAY_PROGRESS,
        Rect::new(320, 86, 598, 114),
        "Day Progress",
        &prog_val,
    );

    let filters = [
        (ID_FILTER_ALL, TaskFilter::All, "Filter: All"),
        (ID_FILTER_OPEN, TaskFilter::Open, "Filter: Open"),
        (ID_FILTER_HIGH, TaskFilter::High, "Filter: High"),
        (ID_FILTER_DONE, TaskFilter::Done, "Filter: Done"),
    ];
    for (id, f, lbl) in filters {
        tree.button(id, layout::filter_rect(f), lbl, true, state.filter == f);
    }

    // Quick-add input row
    tree.textbox(
        ID_QUICK_INPUT,
        layout::QUICK_INPUT_RECT,
        "New Task Title",
        &state.draft_title,
        state.draft_focused,
    );
    let time_lbl = match state.draft_time {
        Some(m) => format!("Draft Time: {}", format_hhmm(m)),
        None => String::from("Draft Time: Todo"),
    };
    tree.button(ID_QUICK_TIME, layout::QUICK_TIME_BTN, &time_lbl, true, false);
    let prio_lbl = format!("Draft Priority: {}", state.draft_priority.label());
    tree.button(ID_QUICK_PRIO, layout::QUICK_PRIO_BTN, &prio_lbl, true, false);
    tree.button(ID_QUICK_ADD, layout::QUICK_ADD_BTN, "Add Task", true, false);

    // Draft category buttons
    let cats = [
        (ID_CAT_WORK, Category::Work, "Tag: Work"),
        (ID_CAT_DEV, Category::Dev, "Tag: Dev"),
        (ID_CAT_STUDY, Category::Study, "Tag: Study"),
        (ID_CAT_LIFE, Category::Life, "Tag: Life"),
    ];
    for (id, cat, lbl) in cats {
        tree.button(
            id,
            layout::draft_cat_rect(cat),
            lbl,
            true,
            state.draft_category == cat,
        );
    }

    // ScrollArea container for visible task rows (`parent_id = ID_TASK_SCROLL`)
    let shown_count = vis.len().saturating_sub(state.task_scroll).min(TASK_VISIBLE_ROWS);
    let scroll_val = if vis.is_empty() {
        String::from("0 tasks")
    } else {
        format!(
            "rows {}-{}/{}",
            state.task_scroll + 1,
            state.task_scroll + shown_count,
            vis.len()
        )
    };
    tree.scrollarea(ID_TASK_SCROLL, layout::TASK_LIST_AREA, "Task List", &scroll_val);

    // Visible task rows (up to 6 rows x 4 controls = 24 nodes)
    for (row_idx, &task_idx) in vis
        .iter()
        .skip(state.task_scroll)
        .take(TASK_VISIBLE_ROWS)
        .enumerate()
    {
        let task = &state.tasks[task_idx];
        let row_num = state.task_scroll + row_idx + 1;
        let selected = state.selected_task_id == Some(task.id);
        let is_focus = state.pomodoro.active_task_id == Some(task.id);

        let row_lbl = format!("#{row_num} {}", truncate_chars(&task.title, 48));
        let row_val = format!(
            "{} | {} | {}m | {} | {} | {}/{} pom{}",
            if task.done { "Done" } else { "Open" },
            task.format_time_slot(),
            task.duration_min,
            task.priority.label(),
            task.category.label(),
            task.pomodoros_done,
            task.pomodoros_est,
            if is_focus { " | ACTIVE" } else { "" }
        );
        tree.list_item_in(
            ID_TASK_ROW_BASE + row_idx as u32,
            ID_TASK_SCROLL,
            layout::task_row_rect(row_idx),
            &row_lbl,
            &row_val,
            selected,
        );

        let chk_lbl = format!("Done #{row_num}: {}", truncate_chars(&task.title, 42));
        tree.checkbox(
            ID_TASK_CHECK_BASE + row_idx as u32,
            layout::task_check_rect(row_idx),
            &chk_lbl,
            task.done,
            true,
        );

        let prio_row_lbl = format!("Priority #{row_num}: {}", task.priority.label());
        tree.button(
            ID_TASK_PRIO_BASE + row_idx as u32,
            layout::task_prio_rect(row_idx),
            &prio_row_lbl,
            true,
            false,
        );

        let del_lbl = format!("Delete #{row_num}: {}", truncate_chars(&task.title, 40));
        tree.button(
            ID_TASK_DEL_BASE + row_idx as u32,
            layout::task_delete_rect(row_idx),
            &del_lbl,
            true,
            false,
        );
    }

    // Selected task detail strip
    if let Some(sel) = state.selected_task() {
        let sel_val = format!(
            "{} | {} | {}m | {} | {} | {}",
            truncate_chars(&sel.title, 36),
            sel.format_time_slot(),
            sel.duration_min,
            sel.priority.label(),
            sel.category.label(),
            if sel.done { "Done" } else { "Open" }
        );
        tree.label_val(
            ID_OUT_SELECTED_TASK,
            Rect::new(326, 472, 792, 491),
            "Selected Task",
            &sel_val,
        );
        tree.button(
            ID_DETAIL_DEC_DUR,
            layout::DETAIL_DEC_DUR,
            "Duration -15m",
            true,
            false,
        );
        tree.button(
            ID_DETAIL_INC_DUR,
            layout::DETAIL_INC_DUR,
            "Duration +15m",
            true,
            false,
        );
        let dtag = format!("Selected Tag: {}", sel.category.label());
        tree.button(ID_DETAIL_TAG, layout::DETAIL_TAG_BTN, &dtag, true, false);
        let dtime = format!("Selected Time: {}", sel.format_time_slot());
        tree.button(ID_DETAIL_TIME, layout::DETAIL_TIME_BTN, &dtime, true, false);
        tree.button(
            ID_DETAIL_NEXT_DAY,
            layout::DETAIL_NEXT_DAY,
            "Move Selected +1d",
            true,
            false,
        );
        tree.button(
            ID_DETAIL_FOCUS,
            layout::DETAIL_FOCUS_BTN,
            "Focus Selected Task",
            true,
            state.pomodoro.active_task_id == Some(sel.id),
        );
        tree.button(
            ID_DETAIL_TOGGLE,
            layout::DETAIL_TOGGLE_BTN,
            if sel.done {
                "Reopen Selected Task"
            } else {
                "Mark Selected Done"
            },
            true,
            sel.done,
        );
    } else {
        tree.label_val(
            ID_OUT_SELECTED_TASK,
            layout::DETAIL_CARD,
            "Selected Task",
            "None selected",
        );
    }

    // Calendar in-month day cells (28..31 nodes as Button with CAP_INVOKE | CAP_SELECT so
    // compsrv's 20-item ListItem viewport cap never truncates calendar days!)
    let grid = month_grid(state.view_year, state.view_month);
    let m_short = month_short(state.view_month);
    for (idx, cell) in grid.iter().enumerate() {
        if !cell.in_month {
            continue;
        }
        let day_num = cell.date.day;
        let (tot, dn, _) = state.day_counts(cell.date);
        let lbl = match (cell.date == state.today, tot > 0) {
            (true, true) => format!("{m_short} {day_num} (Today, {tot})"),
            (true, false) => format!("{m_short} {day_num} (Today)"),
            (false, true) => format!("{m_short} {day_num} ({tot})"),
            (false, false) => format!("{m_short} {day_num}"),
        };
        let val = if tot > 0 {
            format!("{tot} tasks ({dn} done)")
        } else {
            String::new()
        };
        let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
        if cell.date == state.selected_date {
            st |= ST_SELECTED;
        }
        tree.push(
            ID_CAL_DAY_BASE + u32::from(day_num),
            Role::Button,
            st,
            layout::cal_cell_rect(idx),
            &lbl,
            &val,
        );
    }
}

fn build_focus_nodes(tree: &mut SemanticTree, state: &PlannerState) {
    let f_lbl = format!("Focus Phase ({}m)", state.pomodoro.focus_min);
    let s_lbl = format!("Short Break ({}m)", state.pomodoro.short_min);
    let l_lbl = format!("Long Break ({}m)", state.pomodoro.long_min);
    tree.button(
        ID_FOCUS_PHASE_FOCUS,
        layout::FOCUS_PHASE_FOCUS,
        &f_lbl,
        true,
        state.pomodoro.phase == PomodoroPhase::Focus,
    );
    tree.button(
        ID_FOCUS_PHASE_SHORT,
        layout::FOCUS_PHASE_SHORT,
        &s_lbl,
        true,
        state.pomodoro.phase == PomodoroPhase::ShortBreak,
    );
    tree.button(
        ID_FOCUS_PHASE_LONG,
        layout::FOCUS_PHASE_LONG,
        &l_lbl,
        true,
        state.pomodoro.phase == PomodoroPhase::LongBreak,
    );

    let run_state = if state.pomodoro.running {
        "RUNNING"
    } else if state.pomodoro.progress_permille() > 0 {
        "PAUSED"
    } else {
        "READY"
    };
    let clock_val = format!(
        "{} | {} | {} | Cycle {}/4 | {}%",
        state.pomodoro.phase.label(),
        state.pomodoro.format_mmss(),
        run_state,
        state.pomodoro.cycle_count,
        state.pomodoro.progress_permille() / 10
    );
    tree.slider(
        ID_OUT_FOCUS_CLOCK,
        Rect::from_xywh(
            layout::FOCUS_RING_CX - 100,
            layout::FOCUS_RING_CY - 100,
            200,
            200,
        ),
        "Pomodoro Clock",
        &clock_val,
        true,
        false,
    );

    tree.button(
        ID_FOCUS_TOGGLE,
        layout::FOCUS_START_BTN,
        if state.pomodoro.running {
            "Pause Timer"
        } else {
            "Start Focus"
        },
        true,
        state.pomodoro.running,
    );
    tree.button(
        ID_FOCUS_RESET,
        layout::FOCUS_RESET_BTN,
        "Reset Timer",
        true,
        false,
    );
    tree.button(
        ID_FOCUS_SKIP,
        layout::FOCUS_SKIP_BTN,
        "Skip Phase",
        true,
        false,
    );
    tree.button(
        ID_FOCUS_MINUS5,
        layout::FOCUS_MINUS5_BTN,
        "Timer -5m",
        true,
        false,
    );
    tree.button(
        ID_FOCUS_PLUS5,
        layout::FOCUS_PLUS5_BTN,
        "Timer +5m",
        true,
        false,
    );

    let presets = [
        (
            ID_FOCUS_PRESET_CLASSIC,
            PomodoroPreset::Classic,
            "Preset: Classic 25/5",
        ),
        (
            ID_FOCUS_PRESET_DEEP,
            PomodoroPreset::Deep,
            "Preset: Deep 50/10",
        ),
        (
            ID_FOCUS_PRESET_SPRINT,
            PomodoroPreset::Sprint,
            "Preset: Sprint 15/3",
        ),
    ];
    for (id, preset, lbl) in presets {
        tree.button(
            id,
            layout::focus_preset_rect(preset),
            lbl,
            true,
            state.pomodoro.preset == preset,
        );
    }

    if let Some(task) = state.active_focus_task() {
        let active_val = format!(
            "{} | {} {} ({}m) | {} | {}/{} pom",
            truncate_chars(&task.title, 34),
            task.date.format_iso(),
            task.format_time_slot(),
            task.duration_min,
            task.category.label(),
            task.pomodoros_done,
            task.pomodoros_est
        );
        tree.panel(
            ID_OUT_FOCUS_ACTIVE,
            Rect::new(484, 88, 796, 166),
            "Active Focus Task",
            &active_val,
        );
        tree.button(
            ID_FOCUS_MARK_DONE,
            layout::FOCUS_MARK_DONE_BTN,
            if task.done {
                "Reopen Active Task"
            } else {
                "Mark Active Task Done"
            },
            true,
            task.done,
        );
        tree.button(
            ID_FOCUS_LOG_POM,
            layout::FOCUS_LOG_POM_BTN,
            "Log +1 Pomodoro",
            true,
            false,
        );
    } else {
        tree.panel(
            ID_OUT_FOCUS_ACTIVE,
            layout::FOCUS_ACTIVE_CARD,
            "Active Focus Task",
            "No task linked",
        );
    }

    let picker = state.focus_picker_indices();
    let pick_val = format!("{} open tasks", picker.len());
    tree.scrollarea(
        ID_FOCUS_PICK_SCROLL,
        layout::FOCUS_PICKER_CARD,
        "Focus Task Picker",
        &pick_val,
    );
    for (i, &task_idx) in picker.iter().take(FOCUS_PICKER_ROWS).enumerate() {
        let task = &state.tasks[task_idx];
        let linked = state.pomodoro.active_task_id == Some(task.id);
        let lbl = format!("Focus #{}: {}", i + 1, truncate_chars(&task.title, 44));
        let val = format!(
            "{}/{} pom | {} | {}",
            task.pomodoros_done,
            task.pomodoros_est,
            task.priority.label(),
            task.format_time_slot()
        );
        tree.list_item_in(
            ID_FOCUS_PICK_BASE + i as u32,
            ID_FOCUS_PICK_SCROLL,
            layout::focus_picker_row(i),
            &lbl,
            &val,
            linked,
        );
    }

    let stats_val = format!(
        "Sessions: {} | Focus Min: {}m | Cycle: {}/4",
        state.pomodoro.completed_today,
        state.pomodoro.focus_minutes_today,
        state.pomodoro.cycle_count
    );
    tree.panel(
        ID_OUT_FOCUS_STATS,
        Rect::from_xywh(482, 418, 312, 44),
        "Focus Stats",
        &stats_val,
    );

    let log_val = if state.pomodoro.log.is_empty() {
        String::from("No completed sessions yet")
    } else {
        let mut parts = Vec::new();
        for entry in state.pomodoro.log.iter().take(2) {
            parts.push(format!(
                "{}m {}",
                entry.minutes,
                truncate_chars(&entry.task_title, 28)
            ));
        }
        parts.join("; ")
    };
    tree.label_val(
        ID_OUT_FOCUS_LOG,
        Rect::from_xywh(482, 468, 316, 48),
        "Recent Sessions",
        &log_val,
    );
}

fn build_export_nodes(tree: &mut SemanticTree, state: &PlannerState) {
    let (ics_text, stats) = state.build_ics();

    let scopes = [
        (
            ID_EXP_SCOPE_ALL,
            IcsScope::All,
            "Scope: All Scheduled Items",
        ),
        (
            ID_EXP_SCOPE_MONTH,
            IcsScope::CurrentMonth,
            "Scope: Current Calendar Month",
        ),
        (
            ID_EXP_SCOPE_DAY,
            IcsScope::SelectedDay,
            "Scope: Selected Day Only",
        ),
    ];
    for (id, scope, lbl) in scopes {
        tree.button(
            id,
            layout::export_scope_rect(scope),
            lbl,
            true,
            state.ics_options.scope == scope,
        );
    }

    tree.checkbox(
        ID_EXP_OPT_VEVENT,
        layout::EXPORT_OPT_VEVENT,
        "Timed Events (VEVENT)",
        state.ics_options.include_vevent,
        true,
    );
    tree.checkbox(
        ID_EXP_OPT_VTODO,
        layout::EXPORT_OPT_VTODO,
        "Tasks & Checklists (VTODO)",
        state.ics_options.include_vtodo,
        true,
    );
    tree.checkbox(
        ID_EXP_OPT_DONE,
        layout::EXPORT_OPT_DONE,
        "Include Completed Items",
        state.ics_options.include_completed,
        true,
    );

    let sum_val = format!(
        "{} VEVENT | {} VTODO | {} B",
        stats.vevent_count, stats.vtodo_count, stats.byte_len
    );
    tree.label_val(
        ID_OUT_EXP_SUMMARY,
        Rect::from_xywh(24, 310, 248, 38),
        "Export Summary",
        &sum_val,
    );

    tree.button(
        ID_EXP_WRITE,
        layout::EXPORT_WRITE_BTN,
        "Export schedule.ics",
        true,
        false,
    );
    tree.button(
        ID_EXP_COPY,
        layout::EXPORT_COPY_BTN,
        "Copy .ics to Clipboard",
        true,
        false,
    );
    tree.button(
        ID_EXP_SAVE,
        layout::EXPORT_SAVE_BTN,
        "Save Planner State",
        true,
        false,
    );
    tree.button(
        ID_EXP_RESET,
        layout::EXPORT_RESET_BTN,
        "Reset Demo Schedule",
        true,
        false,
    );

    let files_val = if state.saved_files.is_empty() {
        String::from("No files written yet")
    } else {
        let mut parts = Vec::new();
        for f in state.saved_files.iter().take(2) {
            parts.push(format!("{} ({} B)", truncate_chars(&f.name, 20), f.size));
        }
        parts.join(", ")
    };
    tree.label_val(
        ID_OUT_EXP_FILES,
        Rect::from_xywh(24, 458, 248, 60),
        "Saved Appdata Files",
        &files_val,
    );

    tree.button(
        ID_EXP_SCROLL_UP,
        layout::EXPORT_SCROLL_UP,
        "Scroll Preview Up",
        true,
        false,
    );
    tree.button(
        ID_EXP_SCROLL_DOWN,
        layout::EXPORT_SCROLL_DOWN,
        "Scroll Preview Down",
        true,
        false,
    );

    let lines: Vec<&str> = ics_text.split("\r\n").filter(|l| !l.is_empty()).collect();
    let total_lines = lines.len();
    let max_scroll = total_lines.saturating_sub(ICS_PREVIEW_LINES);
    let scroll = state.ics_scroll.min(max_scroll);
    let first_shown = if total_lines == 0 { 0 } else { scroll + 1 };
    let last_shown = (scroll + ICS_PREVIEW_LINES).min(total_lines);
    let sample = lines
        .iter()
        .skip(scroll)
        .take(3)
        .copied()
        .collect::<Vec<_>>()
        .join(" | ");
    let doc_val = format!("L{first_shown}-{last_shown}/{total_lines}: {sample}");
    tree.document(
        ID_EXP_PREVIEW_DOC,
        layout::EXPORT_CODE_VIEW,
        "iCalendar .ics Preview",
        &doc_val,
        false,
    );
}

// ---------------------------------------------------------------------------
// Parsing, Scroll, Adjust & Command Execution Helpers
// ---------------------------------------------------------------------------

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let b = t.as_bytes();
        if (b[0] == b'"' && b[b.len() - 1] == b'"') || (b[0] == b'\'' && b[b.len() - 1] == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || verb_eq(a, "toggle") {
        Some(!cur)
    } else if verb_eq(a, "on") || verb_eq(a, "true") || a == "1" {
        Some(true)
    } else if verb_eq(a, "off") || verb_eq(a, "false") || a == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_hhmm(s: &str) -> Option<u16> {
    let t = s.trim();
    let (h_s, m_s) = t.split_once(':')?;
    let h = h_s.parse::<u16>().ok()?;
    let m = m_s.parse::<u16>().ok()?;
    if h < 24 && m < 60 {
        Some(h * 60 + m)
    } else {
        None
    }
}

fn parse_priority_opt(s: &str) -> Option<Priority> {
    let a = s.trim();
    if verb_eq(a, "high") || verb_eq(a, "h") {
        Some(Priority::High)
    } else if verb_eq(a, "med") || verb_eq(a, "medium") || verb_eq(a, "m") {
        Some(Priority::Medium)
    } else if verb_eq(a, "low") || verb_eq(a, "l") {
        Some(Priority::Low)
    } else {
        None
    }
}

fn parse_category_opt(s: &str) -> Option<Category> {
    let a = s.trim();
    if verb_eq(a, "work") {
        Some(Category::Work)
    } else if verb_eq(a, "dev") {
        Some(Category::Dev)
    } else if verb_eq(a, "study") {
        Some(Category::Study)
    } else if verb_eq(a, "life") {
        Some(Category::Life)
    } else {
        None
    }
}

fn strip_kv_tokens(raw: &str) -> String {
    let mut parts = Vec::new();
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    while i < len {
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }
        if bytes[i] == b'"' || bytes[i] == b'\'' {
            let q = bytes[i];
            i += 1;
            let start = i;
            while i < len && bytes[i] != q {
                i += 1;
            }
            parts.push(&raw[start..i]);
            if i < len {
                i += 1;
            }
            continue;
        }
        let start = i;
        while i < len && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let tok = &raw[start..i];
        if let Some((k, _)) = tok.split_once('=') {
            if verb_eq(k, "time")
                || verb_eq(k, "prio")
                || verb_eq(k, "priority")
                || verb_eq(k, "cat")
                || verb_eq(k, "category")
                || verb_eq(k, "tag")
            {
                continue;
            }
        }
        parts.push(tok);
    }
    parts.join(" ")
}

fn handle_task_scroll(state: &mut PlannerState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = state.visible_task_indices().len();
    let max_s = total.saturating_sub(TASK_VISIBLE_ROWS);
    if verb_eq(s, "up") {
        state.scroll_tasks(-1, TASK_VISIBLE_ROWS);
    } else if verb_eq(s, "down") {
        state.scroll_tasks(1, TASK_VISIBLE_ROWS);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_tasks(-(TASK_VISIBLE_ROWS as isize), TASK_VISIBLE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_tasks(TASK_VISIBLE_ROWS as isize, TASK_VISIBLE_ROWS);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.task_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.task_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, state.task_scroll as i32, 1, 0, max_s as i32) {
        state.task_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("Task list scroll {}/{}", state.task_scroll, max_s);
    SemanticOutcome::Ok
}

fn handle_ics_scroll(state: &mut PlannerState, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = state.ics_line_count();
    let max_s = total.saturating_sub(ICS_PREVIEW_LINES);
    if verb_eq(s, "up") {
        state.ics_scroll = state.ics_scroll.saturating_sub(5);
    } else if verb_eq(s, "down") {
        state.ics_scroll = (state.ics_scroll + 5).min(max_s);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.ics_scroll = state.ics_scroll.saturating_sub(ICS_PREVIEW_LINES);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.ics_scroll = (state.ics_scroll + ICS_PREVIEW_LINES).min(max_s);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.ics_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.ics_scroll = max_s;
    } else if let Some(v) = parse_adjust_delta(s, state.ics_scroll as i32, 5, 0, max_s as i32) {
        state.ics_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.status = format!("Preview scrolled to line {}", state.ics_scroll + 1);
    SemanticOutcome::Ok
}

fn handle_pomo_duration_adjust(state: &mut PlannerState, arg: &str) -> SemanticOutcome {
    let s = arg
        .trim()
        .strip_suffix('m')
        .or_else(|| arg.trim().strip_suffix("min"))
        .unwrap_or(arg.trim())
        .trim();
    let cur = match state.pomodoro.phase {
        PomodoroPhase::Focus => state.pomodoro.focus_min,
        PomodoroPhase::ShortBreak => state.pomodoro.short_min,
        PomodoroPhase::LongBreak => state.pomodoro.long_min,
    } as i32;
    let Some(next) = parse_adjust_delta(s, cur, 5, 1, 90) else {
        return SemanticOutcome::Unsupported;
    };
    let delta = (next - cur) as i16;
    state.pomodoro.adjust_current_minutes(delta);
    state.dirty = true;
    state.status = format!(
        "{} duration set to {}",
        state.pomodoro.phase.label(),
        state.pomodoro.format_mmss()
    );
    SemanticOutcome::Ok
}

fn handle_task_duration_adjust(state: &mut PlannerState, arg: &str) -> SemanticOutcome {
    let Some(sel_id) = state.selected_task_id else {
        return SemanticOutcome::Unsupported;
    };
    let cur = match state.selected_task() {
        Some(t) => t.duration_min as i32,
        None => return SemanticOutcome::Unsupported,
    };
    let s = arg
        .trim()
        .strip_suffix('m')
        .or_else(|| arg.trim().strip_suffix("min"))
        .unwrap_or(arg.trim())
        .trim();
    let Some(next) = parse_adjust_delta(s, cur, 15, 15, 360) else {
        return SemanticOutcome::Unsupported;
    };
    state.adjust_task_duration(sel_id, (next - cur) as i16);
    SemanticOutcome::Ok
}

fn resolve_task_id_arg(state: &PlannerState, arg: &str) -> Option<u32> {
    let a = arg.trim();
    if a.is_empty() {
        return state.selected_task_id;
    }
    let idx = a.parse::<usize>().ok()?;
    let vis = state.visible_task_indices();
    vis.get(idx).map(|&ti| state.tasks[ti].id)
}

/// Execute a Semantic Control v3 command string against `PlannerState`.
pub fn execute_command(state: &mut PlannerState, raw: &str) -> (SemanticOutcome, SideEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        let tab = if verb_eq(a, "planner") || a == "0" || a == "1" {
            ViewTab::Planner
        } else if verb_eq(a, "focus") || verb_eq(a, "pomodoro") || a == "2" {
            ViewTab::Focus
        } else if verb_eq(a, "export") || verb_eq(a, "ics") || a == "3" {
            ViewTab::Export
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.draft_focused = false;
        state.tab = tab;
        state.status = format!("Switched to {} view", tab.label());
        let eff = if tab == ViewTab::Export {
            SideEffect::RefreshFiles
        } else {
            SideEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "date") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "today") {
            state.goto_today();
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        if verb_eq(a, "prev") || verb_eq(a, "yesterday") {
            state.step_day(-1);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        if verb_eq(a, "next") || verb_eq(a, "tomorrow") {
            state.step_day(1);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        if let Some(d) = Date::parse_iso(a) {
            state.select_date(d);
            state.status = format!("Selected {}", d.format_header());
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        if let Ok(delta) = a.parse::<i64>() {
            state.step_day(delta);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "month") {
        let a = args.trim();
        let delta = if verb_eq(a, "prev") {
            -1
        } else if verb_eq(a, "next") {
            1
        } else if let Ok(n) = a.parse::<i32>() {
            n
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.step_month(delta);
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "filter") {
        let a = args.trim();
        let f = if verb_eq(a, "all") {
            TaskFilter::All
        } else if verb_eq(a, "open") {
            TaskFilter::Open
        } else if verb_eq(a, "high") {
            TaskFilter::High
        } else if verb_eq(a, "done") {
            TaskFilter::Done
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.filter = f;
        state.task_scroll = 0;
        state.ensure_valid_selection();
        let count = state.visible_task_indices().len();
        state.status = format!("Filter: {} ({count} shown)", f.label());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "task.add") {
        if let Some(t_str) = parse_kv_arg(args, "time") {
            if verb_eq(t_str, "todo") || verb_eq(t_str, "none") {
                state.draft_time = None;
            } else if let Some(m) = parse_hhmm(t_str) {
                state.draft_time = Some(m);
            } else {
                return (SemanticOutcome::Unsupported, SideEffect::None);
            }
        }
        if let Some(p_str) = parse_kv_arg(args, "prio").or_else(|| parse_kv_arg(args, "priority")) {
            let Some(p) = parse_priority_opt(p_str) else {
                return (SemanticOutcome::Unsupported, SideEffect::None);
            };
            state.draft_priority = p;
        }
        if let Some(c_str) = parse_kv_arg(args, "cat")
            .or_else(|| parse_kv_arg(args, "category"))
            .or_else(|| parse_kv_arg(args, "tag"))
        {
            let Some(c) = parse_category_opt(c_str) else {
                return (SemanticOutcome::Unsupported, SideEffect::None);
            };
            state.draft_category = c;
        }
        let title_str = strip_kv_tokens(args);
        let clean = sanitize_utf8(unquote_if_wrapped(&title_str), MAX_TITLE_LEN * 4);
        if clean.trim().is_empty() {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        }
        state.draft_title = truncate_chars(clean.trim(), MAX_TITLE_LEN);
        if state.add_draft_task() {
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "task.select") {
        let a = args.trim();
        if verb_eq(a, "up") || verb_eq(a, "prev") {
            state.select_task_offset(-1, TASK_VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        if verb_eq(a, "down") || verb_eq(a, "next") {
            state.select_task_offset(1, TASK_VISIBLE_ROWS);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        let Some(tid) = resolve_task_id_arg(state, a) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.selected_task_id = Some(tid);
        state.ensure_selection_visible(TASK_VISIBLE_ROWS);
        if let Some(t) = state.selected_task() {
            let title = truncate_chars(&t.title, 40);
            state.status = format!("Selected: {title}");
        }
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "task.toggle") {
        let Some(tid) = resolve_task_id_arg(state, args) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.selected_task_id = Some(tid);
        state.toggle_task_done(tid);
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "task.priority") {
        let Some(tid) = state.selected_task_id else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_task_priority(tid);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        let Some(p) = parse_priority_opt(a) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        if let Some(t) = state.tasks.iter_mut().find(|t| t.id == tid) {
            t.priority = p;
            state.dirty = true;
            state.ensure_valid_selection();
            state.status = format!("Priority set to {}", p.label());
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "task.category") {
        let Some(tid) = state.selected_task_id else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_task_category(tid);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        let Some(c) = parse_category_opt(a) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        if let Some(t) = state.tasks.iter_mut().find(|t| t.id == tid) {
            t.category = c;
            state.dirty = true;
            state.status = format!("Tag set to {}", c.label());
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "task.time") {
        let Some(tid) = state.selected_task_id else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") || verb_eq(a, "cycle") {
            state.cycle_task_time(tid);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        let new_time = if verb_eq(a, "todo") || verb_eq(a, "none") {
            None
        } else if let Some(m) = parse_hhmm(a) {
            Some(m)
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        if let Some(t) = state.tasks.iter_mut().find(|t| t.id == tid) {
            t.start_min = new_time;
            let slot = t.format_time_slot();
            state.dirty = true;
            state.status = format!("Time slot set to {slot}");
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "task.duration") {
        return (handle_task_duration_adjust(state, args), SideEffect::None);
    }

    if verb_eq(verb, "task.reschedule") {
        let Some(tid) = state.selected_task_id else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        let a = args.trim();
        if a.is_empty() || a == "+1" || verb_eq(a, "next") {
            state.reschedule_task_next_day(tid);
            return (SemanticOutcome::Ok, SideEffect::None);
        }
        if let Some(d) = Date::parse_iso(a) {
            if let Some(t) = state.tasks.iter_mut().find(|t| t.id == tid) {
                t.date = d;
                state.dirty = true;
                state.ensure_valid_selection();
                state.status = format!("Rescheduled task to {}", d.format_iso());
                return (SemanticOutcome::Ok, SideEffect::None);
            }
        } else if let Ok(delta) = a.parse::<i64>() {
            if let Some(t) = state.tasks.iter_mut().find(|t| t.id == tid) {
                t.date = t.date.add_days(delta);
                let iso = t.date.format_iso();
                state.dirty = true;
                state.ensure_valid_selection();
                state.status = format!("Rescheduled task to {iso}");
                return (SemanticOutcome::Ok, SideEffect::None);
            }
        }
        return (SemanticOutcome::Unsupported, SideEffect::None);
    }

    if verb_eq(verb, "task.delete") {
        let Some(tid) = resolve_task_id_arg(state, args) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.delete_task(tid);
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "task.focus") {
        let (first, rest) = parse_command_line(args);
        let (tid_opt, open) = if verb_eq(first, "open") {
            (state.selected_task_id, true)
        } else {
            let tid = resolve_task_id_arg(state, first);
            (tid, verb_eq(rest.trim(), "open"))
        };
        let Some(tid) = tid_opt else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.focus_task(tid, open);
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "task.scroll") {
        return (handle_task_scroll(state, args), SideEffect::None);
    }

    if verb_eq(verb, "draft.time") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            state.draft_time = next_time_slot(state.draft_time);
        } else if verb_eq(a, "todo") || verb_eq(a, "none") {
            state.draft_time = None;
        } else if let Some(m) = parse_hhmm(a) {
            state.draft_time = Some(m);
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        }
        let slot = match state.draft_time {
            Some(m) => format_hhmm(m),
            None => String::from("Todo"),
        };
        state.status = format!("Draft time slot: {slot}");
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "draft.priority") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "next") {
            state.draft_priority = state.draft_priority.next();
        } else if let Some(p) = parse_priority_opt(a) {
            state.draft_priority = p;
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        }
        state.status = format!("Draft priority: {}", state.draft_priority.label());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "draft.category") {
        let Some(c) = parse_category_opt(args) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.draft_category = c;
        state.status = format!("Draft tag: {}", c.label());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    // Pomodoro Focus Timer commands
    if verb_eq(verb, "pomo.toggle") {
        toggle_pomodoro(state);
        return (SemanticOutcome::Ok, SideEffect::SyncClock);
    }

    if verb_eq(verb, "pomo.reset") {
        state.pomodoro.reset();
        state.status = format!("Timer reset to {}", state.pomodoro.format_mmss());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "pomo.skip") {
        state.pomodoro.skip_phase();
        state.status = format!(
            "Switched phase to {} ({})",
            state.pomodoro.phase.label(),
            state.pomodoro.format_mmss()
        );
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "pomo.phase") {
        let a = args.trim();
        let phase = if verb_eq(a, "focus") {
            PomodoroPhase::Focus
        } else if verb_eq(a, "short") || verb_eq(a, "short_break") {
            PomodoroPhase::ShortBreak
        } else if verb_eq(a, "long") || verb_eq(a, "long_break") {
            PomodoroPhase::LongBreak
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.pomodoro.set_phase(phase);
        state.status = format!(
            "Selected {} ({})",
            phase.label(),
            state.pomodoro.format_mmss()
        );
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "pomo.preset") {
        let a = args.trim();
        let preset = if verb_eq(a, "classic") {
            PomodoroPreset::Classic
        } else if verb_eq(a, "deep") {
            PomodoroPreset::Deep
        } else if verb_eq(a, "sprint") {
            PomodoroPreset::Sprint
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.pomodoro.apply_preset(preset);
        state.dirty = true;
        state.status = format!("Applied {} timer preset", preset.label());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "pomo.duration") {
        return (handle_pomo_duration_adjust(state, args), SideEffect::None);
    }

    if verb_eq(verb, "pomo.log") {
        state.log_manual_pomodoro();
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    // Export .ICS commands
    if verb_eq(verb, "ics.scope") {
        let a = args.trim();
        let scope = if verb_eq(a, "all") {
            IcsScope::All
        } else if verb_eq(a, "month") {
            IcsScope::CurrentMonth
        } else if verb_eq(a, "day") {
            IcsScope::SelectedDay
        } else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.ics_options.scope = scope;
        state.ics_scroll = 0;
        state.status = format!("Export scope: {}", scope.label());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "ics.vevent") {
        let Some(next) = parse_bool_toggle(args, state.ics_options.include_vevent) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.ics_options.include_vevent = next;
        state.ics_scroll = 0;
        state.status = format!("Timed Events (VEVENT): {}", if next { "ON" } else { "OFF" });
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "ics.vtodo") {
        let Some(next) = parse_bool_toggle(args, state.ics_options.include_vtodo) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.ics_options.include_vtodo = next;
        state.ics_scroll = 0;
        state.status = format!("Tasks & Checklists (VTODO): {}", if next { "ON" } else { "OFF" });
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "ics.done") {
        let Some(next) = parse_bool_toggle(args, state.ics_options.include_completed) else {
            return (SemanticOutcome::Unsupported, SideEffect::None);
        };
        state.ics_options.include_completed = next;
        state.ics_scroll = 0;
        state.status = format!("Include Completed: {}", if next { "ON" } else { "OFF" });
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "ics.scroll") {
        return (handle_ics_scroll(state, args), SideEffect::None);
    }

    if verb_eq(verb, "export_ics") {
        let (_, stats) = state.build_ics();
        state.status = format!(
            "Exporting {} VEVENT + {} VTODO ({} B) to schedule.ics",
            stats.vevent_count, stats.vtodo_count, stats.byte_len
        );
        return (SemanticOutcome::Ok, SideEffect::ExportIcs);
    }

    if verb_eq(verb, "copy_ics") {
        let (_, stats) = state.build_ics();
        state.status = format!(
            "Copying {} VEVENT + {} VTODO ({} B) to clipboard",
            stats.vevent_count, stats.vtodo_count, stats.byte_len
        );
        return (SemanticOutcome::Ok, SideEffect::CopyIcs);
    }

    if verb_eq(verb, "save") {
        state.status = String::from("Saving planner state...");
        return (SemanticOutcome::Ok, SideEffect::SaveNow);
    }

    if verb_eq(verb, "reset_sample") {
        let today = state.today;
        let saved = state.saved_files.clone();
        let tab = state.tab;
        let log = core::mem::replace(&mut state.sem_log, app_semantic::SemanticLogger::new("dayplan"));
        *state = PlannerState::with_sample_data(today);
        state.tab = tab;
        state.saved_files = saved;
        state.sem_log = log;
        state.dirty = true;
        state.status = String::from("Restored starter sample schedule");
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "help") {
        state.status = String::from(
            "Cmds: tab date month filter task.* draft.* pomo.* ics.* export_ics copy_ics save reset_sample",
        );
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    if verb_eq(verb, "status") {
        let (tot, dn, mins) = state.day_counts(state.selected_date);
        state.status = format!(
            "{} | {}/{} done ({}m) | {} {} | tab={}",
            state.selected_date.format_iso(),
            dn,
            tot,
            mins,
            state.pomodoro.phase.short_label(),
            state.pomodoro.format_mmss(),
            tab_slug(state.tab),
        );
        return (SemanticOutcome::Ok, SideEffect::None);
    }

    (SemanticOutcome::Unsupported, SideEffect::None)
}

/// Host-testable convenience wrapper for `handle_semantic_act_with_effect`.
#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut PlannerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(state, node_id, action).0
}

/// Executes an incoming OS-native `OP_SEMANTIC_ACT` against `PlannerState` and returns
/// `(SemanticOutcome, SideEffect)` so bare-metal `main.rs` can run VFS/clipboard/clock hooks.
pub fn handle_semantic_act_with_effect(
    state: &mut PlannerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SideEffect) {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command + SetValue fallback
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        };
    }

    // Global top-bar nodes (available on all tabs)
    match node_id {
        ID_TAB_PLANNER => return handle_tab_switch(state, ViewTab::Planner, action),
        ID_TAB_FOCUS => return handle_tab_switch(state, ViewTab::Focus, action),
        ID_TAB_EXPORT => return handle_tab_switch(state, ViewTab::Export, action),
        ID_BTN_TOP_TODAY => {
            return match action {
                SemanticAction::Invoke => {
                    state.draft_focused = false;
                    state.goto_today();
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            };
        }
        ID_BTN_TOP_EXPORT => {
            return match action {
                SemanticAction::Invoke => {
                    state.draft_focused = false;
                    let (_, stats) = state.build_ics();
                    state.status = format!(
                        "Exporting {} VEVENT + {} VTODO ({} B) to schedule.ics",
                        stats.vevent_count, stats.vtodo_count, stats.byte_len
                    );
                    (SemanticOutcome::Ok, SideEffect::ExportIcs)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            };
        }
        _ => {}
    }

    match state.tab {
        ViewTab::Planner => handle_planner_act(state, node_id, action),
        ViewTab::Focus => handle_focus_act(state, node_id, action),
        ViewTab::Export => handle_export_act(state, node_id, action),
    }
}

fn handle_tab_switch(
    state: &mut PlannerState,
    tab: ViewTab,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SideEffect) {
    match action {
        SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
            state.draft_focused = false;
            state.tab = tab;
            state.status = format!("Switched to {} view", tab.label());
            let eff = if tab == ViewTab::Export {
                SideEffect::RefreshFiles
            } else {
                SideEffect::None
            };
            (SemanticOutcome::Ok, eff)
        }
        _ => (SemanticOutcome::Unsupported, SideEffect::None),
    }
}

fn visible_task_id_at(state: &PlannerState, row_idx: usize) -> Option<u32> {
    if row_idx >= TASK_VISIBLE_ROWS {
        return None;
    }
    let vis = state.visible_task_indices();
    vis.get(state.task_scroll + row_idx)
        .map(|&task_idx| state.tasks[task_idx].id)
}

fn handle_planner_act(
    state: &mut PlannerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SideEffect) {
    let blur_if_other = |st: &mut PlannerState| {
        if node_id != ID_QUICK_INPUT {
            st.draft_focused = false;
        }
    };

    match node_id {
        ID_CAL_PREV => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.step_month(-1);
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_CAL_NEXT => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.step_month(1);
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_CAL_TODAY => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.goto_today();
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        id if id > ID_CAL_DAY_BASE
            && id <= ID_CAL_DAY_BASE + u32::from(days_in_month(state.view_year, state.view_month)) =>
        {
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    blur_if_other(state);
                    let day = (id - ID_CAL_DAY_BASE) as u8;
                    if let Some(d) = Date::new(state.view_year, state.view_month, day) {
                        state.select_date(d);
                        state.status = format!("Selected {}", d.format_header());
                        (SemanticOutcome::Ok, SideEffect::None)
                    } else {
                        (SemanticOutcome::NotFound, SideEffect::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        ID_MINI_POMO_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                blur_if_other(state);
                toggle_pomodoro(state);
                (SemanticOutcome::Ok, SideEffect::SyncClock)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_MINI_POMO_RESET => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.pomodoro.reset();
                state.status = format!("Timer reset to {}", state.pomodoro.format_mmss());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_MINI_POMO_SKIP => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.pomodoro.skip_phase();
                state.status = format!(
                    "Switched phase to {} ({})",
                    state.pomodoro.phase.label(),
                    state.pomodoro.format_mmss()
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_MINI_POMO_FULL => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.tab = ViewTab::Focus;
                state.status = String::from("Opened Focus Studio");
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FILTER_ALL | ID_FILTER_OPEN | ID_FILTER_HIGH | ID_FILTER_DONE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                blur_if_other(state);
                let f = match node_id {
                    ID_FILTER_OPEN => TaskFilter::Open,
                    ID_FILTER_HIGH => TaskFilter::High,
                    ID_FILTER_DONE => TaskFilter::Done,
                    _ => TaskFilter::All,
                };
                state.filter = f;
                state.task_scroll = 0;
                state.ensure_valid_selection();
                let count = state.visible_task_indices().len();
                state.status = format!("Filter: {} ({count} shown)", f.label());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_QUICK_INPUT => match action {
            SemanticAction::Focus => {
                state.draft_focused = true;
                state.status =
                    String::from("New task input focused — type title and press Enter");
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::SetValue(text) => {
                let clean = sanitize_utf8(text, MAX_TITLE_LEN * 4);
                state.draft_title = truncate_chars(clean.trim(), MAX_TITLE_LEN);
                state.draft_focused = true;
                if state.draft_title.is_empty() {
                    state.status = String::from("Cleared new task draft");
                } else {
                    state.status = format!(
                        "Draft task: '{}' — press Enter or Add Task",
                        truncate_chars(&state.draft_title, 34)
                    );
                }
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::Invoke => {
                if !state.draft_title.trim().is_empty() {
                    state.add_draft_task();
                } else {
                    state.draft_focused = true;
                    state.status =
                        String::from("New task input focused — type title and press Enter");
                }
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_QUICK_TIME => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.draft_time = next_time_slot(state.draft_time);
                let slot = match state.draft_time {
                    Some(m) => format_hhmm(m),
                    None => String::from("Todo"),
                };
                state.status = format!("Draft time slot: {slot}");
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_QUICK_PRIO => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.draft_priority = state.draft_priority.next();
                state.status = format!("Draft priority: {}", state.draft_priority.label());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_QUICK_ADD => match action {
            SemanticAction::Invoke => {
                blur_if_other(state);
                state.add_draft_task();
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_CAT_WORK | ID_CAT_DEV | ID_CAT_STUDY | ID_CAT_LIFE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                blur_if_other(state);
                let cat = match node_id {
                    ID_CAT_DEV => Category::Dev,
                    ID_CAT_STUDY => Category::Study,
                    ID_CAT_LIFE => Category::Life,
                    _ => Category::Work,
                };
                state.draft_category = cat;
                state.status = format!("Draft tag: {}", cat.label());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_TASK_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                blur_if_other(state);
                (handle_task_scroll(state, arg), SideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        id if (ID_TASK_ROW_BASE..ID_TASK_ROW_BASE + TASK_VISIBLE_ROWS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                blur_if_other(state);
                return (handle_task_scroll(state, arg), SideEffect::None);
            }
            let row_idx = (id - ID_TASK_ROW_BASE) as usize;
            let Some(task_id) = visible_task_id_at(state, row_idx) else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    blur_if_other(state);
                    state.selected_task_id = Some(task_id);
                    if let Some(t) = state.selected_task() {
                        let title = truncate_chars(&t.title, 40);
                        state.status = format!("Selected: {title}");
                    }
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                SemanticAction::Toggle => {
                    blur_if_other(state);
                    state.selected_task_id = Some(task_id);
                    state.toggle_task_done(task_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        id if (ID_TASK_CHECK_BASE..ID_TASK_CHECK_BASE + TASK_VISIBLE_ROWS as u32).contains(&id) => {
            let row_idx = (id - ID_TASK_CHECK_BASE) as usize;
            let Some(task_id) = visible_task_id_at(state, row_idx) else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    blur_if_other(state);
                    state.selected_task_id = Some(task_id);
                    state.toggle_task_done(task_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        id if (ID_TASK_PRIO_BASE..ID_TASK_PRIO_BASE + TASK_VISIBLE_ROWS as u32).contains(&id) => {
            let row_idx = (id - ID_TASK_PRIO_BASE) as usize;
            let Some(task_id) = visible_task_id_at(state, row_idx) else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    blur_if_other(state);
                    state.selected_task_id = Some(task_id);
                    state.cycle_task_priority(task_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        id if (ID_TASK_DEL_BASE..ID_TASK_DEL_BASE + TASK_VISIBLE_ROWS as u32).contains(&id) => {
            let row_idx = (id - ID_TASK_DEL_BASE) as usize;
            let Some(task_id) = visible_task_id_at(state, row_idx) else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            match action {
                SemanticAction::Invoke => {
                    blur_if_other(state);
                    state.delete_task(task_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        ID_DETAIL_DEC_DUR
        | ID_DETAIL_INC_DUR
        | ID_DETAIL_TAG
        | ID_DETAIL_TIME
        | ID_DETAIL_NEXT_DAY
        | ID_DETAIL_FOCUS
        | ID_DETAIL_TOGGLE => {
            let Some(sel_id) = state.selected_task_id else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            match (node_id, action) {
                (ID_DETAIL_DEC_DUR, SemanticAction::Invoke) => {
                    blur_if_other(state);
                    state.adjust_task_duration(sel_id, -15);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                (ID_DETAIL_DEC_DUR | ID_DETAIL_INC_DUR, SemanticAction::Adjust(arg)) => {
                    blur_if_other(state);
                    (handle_task_duration_adjust(state, arg), SideEffect::None)
                }
                (ID_DETAIL_INC_DUR, SemanticAction::Invoke) => {
                    blur_if_other(state);
                    state.adjust_task_duration(sel_id, 15);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                (ID_DETAIL_TAG, SemanticAction::Invoke) => {
                    blur_if_other(state);
                    state.cycle_task_category(sel_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                (ID_DETAIL_TIME, SemanticAction::Invoke) => {
                    blur_if_other(state);
                    state.cycle_task_time(sel_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                (ID_DETAIL_NEXT_DAY, SemanticAction::Invoke) => {
                    blur_if_other(state);
                    state.reschedule_task_next_day(sel_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                (ID_DETAIL_FOCUS, SemanticAction::Invoke) => {
                    blur_if_other(state);
                    state.focus_task(sel_id, true);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                (ID_DETAIL_TOGGLE, SemanticAction::Invoke | SemanticAction::Toggle) => {
                    blur_if_other(state);
                    state.toggle_task_done(sel_id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        _ => (SemanticOutcome::NotFound, SideEffect::None),
    }
}

fn handle_focus_act(
    state: &mut PlannerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SideEffect) {
    match node_id {
        ID_FOCUS_PHASE_FOCUS | ID_FOCUS_PHASE_SHORT | ID_FOCUS_PHASE_LONG => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let phase = match node_id {
                    ID_FOCUS_PHASE_SHORT => PomodoroPhase::ShortBreak,
                    ID_FOCUS_PHASE_LONG => PomodoroPhase::LongBreak,
                    _ => PomodoroPhase::Focus,
                };
                state.pomodoro.set_phase(phase);
                state.status = format!(
                    "Selected {} ({})",
                    phase.label(),
                    state.pomodoro.format_mmss()
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_OUT_FOCUS_CLOCK => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_pomo_duration_adjust(state, arg), SideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FOCUS_TOGGLE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                toggle_pomodoro(state);
                (SemanticOutcome::Ok, SideEffect::SyncClock)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FOCUS_RESET => match action {
            SemanticAction::Invoke => {
                state.pomodoro.reset();
                state.status = format!("Timer reset to {}", state.pomodoro.format_mmss());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FOCUS_SKIP => match action {
            SemanticAction::Invoke => {
                state.pomodoro.skip_phase();
                state.status = format!(
                    "Switched phase to {} ({})",
                    state.pomodoro.phase.label(),
                    state.pomodoro.format_mmss()
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FOCUS_MINUS5 | ID_FOCUS_PLUS5 => match action {
            SemanticAction::Invoke => {
                let delta = if node_id == ID_FOCUS_MINUS5 { -5 } else { 5 };
                state.pomodoro.adjust_current_minutes(delta);
                state.dirty = true;
                state.status = format!(
                    "{} duration set to {}",
                    state.pomodoro.phase.label(),
                    state.pomodoro.format_mmss()
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                (handle_pomo_duration_adjust(state, arg), SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FOCUS_PRESET_CLASSIC | ID_FOCUS_PRESET_DEEP | ID_FOCUS_PRESET_SPRINT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let preset = match node_id {
                    ID_FOCUS_PRESET_DEEP => PomodoroPreset::Deep,
                    ID_FOCUS_PRESET_SPRINT => PomodoroPreset::Sprint,
                    _ => PomodoroPreset::Classic,
                };
                state.pomodoro.apply_preset(preset);
                state.dirty = true;
                state.status = format!("Applied {} timer preset", preset.label());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_FOCUS_MARK_DONE => {
            let Some(id) = state.pomodoro.active_task_id else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            if state.active_focus_task().is_none() {
                return (SemanticOutcome::NotFound, SideEffect::None);
            }
            match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    state.toggle_task_done(id);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        ID_FOCUS_LOG_POM => {
            if state.active_focus_task().is_none() {
                return (SemanticOutcome::NotFound, SideEffect::None);
            }
            match action {
                SemanticAction::Invoke => {
                    state.log_manual_pomodoro();
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        ID_FOCUS_PICK_SCROLL => match action {
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                let delta = if verb_eq(s, "up") || verb_eq(s, "prev") {
                    -1
                } else if verb_eq(s, "down") || verb_eq(s, "next") {
                    1
                } else {
                    return (SemanticOutcome::Unsupported, SideEffect::None);
                };
                let _ = state.select_focus_picker_offset(delta);
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        id if (ID_FOCUS_PICK_BASE..ID_FOCUS_PICK_BASE + FOCUS_PICKER_ROWS as u32).contains(&id) => {
            let row = (id - ID_FOCUS_PICK_BASE) as usize;
            let picker = state.focus_picker_indices();
            let Some(&task_idx) = picker.get(row) else {
                return (SemanticOutcome::NotFound, SideEffect::None);
            };
            let task_id = state.tasks[task_idx].id;
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    state.focus_task(task_id, false);
                    (SemanticOutcome::Ok, SideEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SideEffect::None),
            }
        }
        _ => (SemanticOutcome::NotFound, SideEffect::None),
    }
}

fn handle_export_act(
    state: &mut PlannerState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SideEffect) {
    match node_id {
        ID_EXP_SCOPE_ALL | ID_EXP_SCOPE_MONTH | ID_EXP_SCOPE_DAY => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let scope = match node_id {
                    ID_EXP_SCOPE_MONTH => IcsScope::CurrentMonth,
                    ID_EXP_SCOPE_DAY => IcsScope::SelectedDay,
                    _ => IcsScope::All,
                };
                state.ics_options.scope = scope;
                state.ics_scroll = 0;
                state.status = format!("Export scope: {}", scope.label());
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_OPT_VEVENT => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.ics_options.include_vevent = !state.ics_options.include_vevent;
                state.ics_scroll = 0;
                state.status = format!(
                    "Timed Events (VEVENT): {}",
                    if state.ics_options.include_vevent { "ON" } else { "OFF" }
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_OPT_VTODO => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.ics_options.include_vtodo = !state.ics_options.include_vtodo;
                state.ics_scroll = 0;
                state.status = format!(
                    "Tasks & Checklists (VTODO): {}",
                    if state.ics_options.include_vtodo { "ON" } else { "OFF" }
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_OPT_DONE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.ics_options.include_completed = !state.ics_options.include_completed;
                state.ics_scroll = 0;
                state.status = format!(
                    "Include Completed: {}",
                    if state.ics_options.include_completed { "ON" } else { "OFF" }
                );
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_WRITE => match action {
            SemanticAction::Invoke => {
                let (_, stats) = state.build_ics();
                state.status = format!(
                    "Exported {} VEVENT + {} VTODO ({} B) to schedule.ics",
                    stats.vevent_count, stats.vtodo_count, stats.byte_len
                );
                (SemanticOutcome::Ok, SideEffect::ExportIcs)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_COPY => match action {
            SemanticAction::Invoke => {
                let (_, stats) = state.build_ics();
                state.status = format!(
                    "Copied {} VEVENT + {} VTODO ({} B) to clipboard",
                    stats.vevent_count, stats.vtodo_count, stats.byte_len
                );
                (SemanticOutcome::Ok, SideEffect::CopyIcs)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_SAVE => match action {
            SemanticAction::Invoke => {
                state.status = String::from("Saving planner state...");
                (SemanticOutcome::Ok, SideEffect::SaveNow)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_RESET => match action {
            SemanticAction::Invoke => {
                let today = state.today;
                let saved = state.saved_files.clone();
                let log = core::mem::replace(
                    &mut state.sem_log,
                    app_semantic::SemanticLogger::new("dayplan"),
                );
                *state = PlannerState::with_sample_data(today);
                state.tab = ViewTab::Export;
                state.saved_files = saved;
                state.sem_log = log;
                state.dirty = true;
                state.status = String::from("Restored starter sample schedule");
                (SemanticOutcome::Ok, SideEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.ics_scroll = state.ics_scroll.saturating_sub(5);
                state.status = format!("Preview scrolled to line {}", state.ics_scroll + 1);
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_ics_scroll(state, arg), SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                let total = state.ics_line_count();
                let max_s = total.saturating_sub(ICS_PREVIEW_LINES);
                state.ics_scroll = (state.ics_scroll + 5).min(max_s);
                state.status = format!("Preview scrolled to line {}", state.ics_scroll + 1);
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_ics_scroll(state, arg), SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        ID_EXP_PREVIEW_DOC => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                state.status = String::from("Focused iCalendar .ics preview (Up/Down to scroll)");
                (SemanticOutcome::Ok, SideEffect::None)
            }
            SemanticAction::Scroll(arg) => (handle_ics_scroll(state, arg), SideEffect::None),
            _ => (SemanticOutcome::Unsupported, SideEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SideEffect::None),
    }
}

fn toggle_pomodoro(state: &mut PlannerState) {
    state.pomodoro.toggle_run();
    state.status = if state.pomodoro.running {
        format!(
            "Pomodoro {} running — {}",
            state.pomodoro.phase.label(),
            state.pomodoro.format_mmss()
        )
    } else {
        format!("Pomodoro paused at {}", state.pomodoro.format_mmss())
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Date, SavedFileInfo, DEFAULT_TODAY};
    use crate::layout::{HEIGHT, WIDTH};
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, is_alt_f4, LogKind,
        SemanticLogger, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL, CAP_SET_VALUE, MOD_ALT_BIT,
        SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, VK_F4,
    };

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut labels: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !labels.contains(&n.label.as_str()),
                    "duplicate interactive label '{}' on node {}",
                    n.label,
                    n.id
                );
                labels.push(n.label.as_str());
            }
        }
    }

    fn validate_json(s: &str) -> Result<(), String> {
        struct P<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> P<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn val(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.obj(),
                    Some(b'[') => self.arr(),
                    Some(b'"') => self.str(),
                    Some(b'0'..=b'9' | b'-') => self.num(),
                    Some(b't') if self.b[self.i..].starts_with(b"true") => {
                        self.i += 4;
                        Ok(())
                    }
                    Some(b'f') if self.b[self.i..].starts_with(b"false") => {
                        self.i += 5;
                        Ok(())
                    }
                    Some(b'n') if self.b[self.i..].starts_with(b"null") => {
                        self.i += 4;
                        Ok(())
                    }
                    other => Err(format!("unexpected {:?} at {}", other, self.i)),
                }
            }
            fn obj(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.str()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.val()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn arr(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.val()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other)),
                    }
                }
            }
            fn str(&mut self) -> Result<(), String> {
                if self.peek() != Some(b'"') {
                    return Err(format!("expected '\"' at {}", self.i));
                }
                self.i += 1;
                while self.i < self.b.len() {
                    match self.b[self.i] {
                        b'"' => {
                            self.i += 1;
                            return Ok(());
                        }
                        b'\\' => {
                            self.i += 2;
                        }
                        c if c < 0x20 => return Err(format!("control char {} at {}", c, self.i)),
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn num(&mut self) -> Result<(), String> {
                if self.peek() == Some(b'-') {
                    self.i += 1;
                }
                let start = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == start {
                    return Err(format!("bad number at {}", self.i));
                }
                Ok(())
            }
        }
        let mut p = P { b: s.as_bytes(), i: 0 };
        p.val()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    #[test]
    fn semantic_tree_valid_on_all_tabs_and_edge_states() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);

        // 1. Default Planner tab (December has 31 days + 6 tasks + selected task)
        let t_planner = build_semantic_tree(&st);
        t_planner.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_planner);
        assert!(t_planner.len() <= app_semantic::MAX_NODES);
        assert!(t_planner.find(NID_APP_CTL).is_some());
        assert!(t_planner.find(ID_TASK_SCROLL).is_some());
        assert_eq!(t_planner.find(ID_TASK_ROW_BASE).unwrap().parent_id, ID_TASK_SCROLL);
        assert!(t_planner.find(ID_OUT_STATUS).is_some());
        assert!(t_planner.find(ID_OUT_HEADER_DATE).is_some());
        assert!(t_planner.find(ID_QUICK_INPUT).is_some());
        assert!(t_planner.find(ID_CAL_DAY_BASE + 25).is_some());
        assert!(t_planner.find(ID_CAL_DAY_BASE + 31).is_some());
        let list_items = t_planner
            .nodes()
            .iter()
            .filter(|n| n.role == Role::ListItem)
            .count();
        assert!(list_items <= 20, "ListItem count {list_items} exceeds 20-item viewport cap");

        // 2. Planner tab with duplicate task titles & focused draft input
        st.draft_title = String::from("Duplicate Title");
        assert!(st.add_draft_task());
        st.draft_title = String::from("Duplicate Title");
        assert!(st.add_draft_task());
        st.draft_focused = true;
        let t_dup = build_semantic_tree(&st);
        t_dup.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_dup);
        assert_ne!(t_dup.find(ID_QUICK_INPUT).unwrap().states & ST_FOCUSED, 0);

        // 3. Planner tab on an empty day (no tasks selected)
        st.select_date(Date::new(2026, 2, 14).unwrap());
        let t_empty = build_semantic_tree(&st);
        t_empty.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_empty);
        assert!(t_empty.find(ID_CAL_DAY_BASE + 28).is_some());
        assert!(t_empty.find(ID_CAL_DAY_BASE + 29).is_none());

        // 4. Focus Studio tab (both paused and running)
        st.goto_today();
        st.tab = ViewTab::Focus;
        let t_focus = build_semantic_tree(&st);
        t_focus.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_focus);
        let clk = t_focus.find(ID_OUT_FOCUS_CLOCK).unwrap();
        assert_eq!(clk.role, Role::Slider);
        assert_ne!(clk.states & CAP_ADJUST, 0);
        assert!(clk.value.contains("25:00"));
        assert!(t_focus.find(ID_OUT_FOCUS_STATS).unwrap().value.contains("Sessions: 2"));
        assert_eq!(t_focus.find(ID_FOCUS_PICK_BASE).unwrap().parent_id, ID_FOCUS_PICK_SCROLL);

        st.pomodoro.toggle_run();
        let t_focus_run = build_semantic_tree(&st);
        t_focus_run.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert!(t_focus_run.find(ID_OUT_FOCUS_CLOCK).unwrap().value.contains("RUNNING"));
        assert_ne!(t_focus.fingerprint(), t_focus_run.fingerprint());

        // 5. Export .ICS tab (with saved files)
        st.tab = ViewTab::Export;
        st.saved_files.push(SavedFileInfo {
            name: String::from("schedule.ics"),
            size: 2048,
        });
        let t_export = build_semantic_tree(&st);
        t_export.assert_valid_v3(WIDTH as i32, HEIGHT as i32);
        assert_unique_interactive_labels(&t_export);
        assert!(t_export.find(ID_EXP_PREVIEW_DOC).unwrap().value.contains("BEGIN:VCALENDAR"));
        assert!(t_export.find(ID_OUT_EXP_FILES).unwrap().value.contains("schedule.ics"));
    }

    #[test]
    fn semantic_act_supports_invoke_set_value_toggle_select_focus_and_not_found() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);

        assert_eq!(
            handle_semantic_act(&mut st, ID_QUICK_INPUT, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert!(st.draft_focused);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                ID_QUICK_INPUT,
                SemanticAction::SetValue("16:15 Semantic QA review")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.draft_title, "16:15 Semantic QA review");
        let count_before = st.tasks.len();
        assert_eq!(
            handle_semantic_act(&mut st, ID_QUICK_ADD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tasks.len(), count_before + 1);
        assert!(st.tasks.iter().any(|t| t.title == "Semantic QA review"));

        let first_id = st.tasks[st.visible_task_indices()[0]].id;
        let done_before = st.tasks.iter().find(|t| t.id == first_id).unwrap().done;
        assert_eq!(
            handle_semantic_act(&mut st, ID_TASK_CHECK_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_ne!(
            st.tasks.iter().find(|t| t.id == first_id).unwrap().done,
            done_before
        );

        assert_eq!(
            handle_semantic_act(&mut st, ID_CAL_DAY_BASE + 26, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_date, Date::new(2026, 12, 26).unwrap());
        let tree_after_cal = build_semantic_tree(&st);
        assert_ne!(
            tree_after_cal.find(ID_CAL_DAY_BASE + 26).unwrap().states & ST_SELECTED,
            0
        );

        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_FOCUS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, ViewTab::Focus);
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(st.pomodoro.running);
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_PRESET_DEEP, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pomodoro.focus_min, 50);
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_PICK_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_EXPORT, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, ViewTab::Export);
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_OPT_VTODO, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(!st.ics_options.include_vtodo);
        let t_exp = build_semantic_tree(&st);
        assert_eq!(t_exp.find(ID_EXP_OPT_VTODO).unwrap().states & ST_CHECKED, 0);
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_SCOPE_DAY, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.ics_options.scope, IcsScope::SelectedDay);

        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_PLANNER, SemanticAction::SetValue("bad")),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_QUICK_INPUT, SemanticAction::Focus),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );

        assert!(is_alt_f4(VK_F4, MOD_ALT_BIT));
        assert!(!is_alt_f4(VK_F4, 0));
    }

    #[test]
    fn semantic_act_detail_bar_filters_scrolling_and_side_effects() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);

        let init_tree = build_semantic_tree(&st);
        let hint_matches: Vec<_> = init_tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0 && n.label.contains("Open Focus Studio"))
            .collect();
        assert_eq!(hint_matches.len(), 1);
        assert_eq!(hint_matches[0].id, ID_MINI_POMO_FULL);

        assert_eq!(
            handle_semantic_act(&mut st, ID_FILTER_DONE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, TaskFilter::Done);
        assert_eq!(
            handle_semantic_act(&mut st, ID_QUICK_INPUT, SemanticAction::SetValue("20:00 Late task")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_QUICK_ADD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filter, TaskFilter::All);
        assert_eq!(st.selected_task().unwrap().title, "Late task");

        let orig_dur = st.selected_task().unwrap().duration_min;
        assert_eq!(
            handle_semantic_act(&mut st, ID_DETAIL_INC_DUR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_task().unwrap().duration_min, orig_dur + 15);
        assert_eq!(
            handle_semantic_act(&mut st, ID_DETAIL_DEC_DUR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_task().unwrap().duration_min, orig_dur);
        assert_eq!(
            handle_semantic_act(&mut st, ID_DETAIL_TAG, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_DETAIL_TIME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_DETAIL_TOGGLE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );

        assert_eq!(
            handle_semantic_act(&mut st, ID_FILTER_OPEN, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_TASK_CHECK_BASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&st).assert_valid_v3(WIDTH as i32, HEIGHT as i32);

        let (out_pomo, eff_pomo) =
            handle_semantic_act_with_effect(&mut st, ID_MINI_POMO_TOGGLE, SemanticAction::Invoke);
        assert_eq!(out_pomo, SemanticOutcome::Ok);
        assert_eq!(eff_pomo, SideEffect::SyncClock);

        let (out_exp, eff_exp) =
            handle_semantic_act_with_effect(&mut st, ID_BTN_TOP_EXPORT, SemanticAction::Invoke);
        assert_eq!(out_exp, SemanticOutcome::Ok);
        assert_eq!(eff_exp, SideEffect::ExportIcs);

        assert_eq!(
            handle_semantic_act(&mut st, ID_MINI_POMO_FULL, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, ViewTab::Focus);
        assert!(st.select_focus_picker_offset(1));
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_LOG_POM, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_PLUS5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_MINUS5, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&st).assert_valid_v3(WIDTH as i32, HEIGHT as i32);

        let (out_tab, eff_tab) =
            handle_semantic_act_with_effect(&mut st, ID_TAB_EXPORT, SemanticAction::Select);
        assert_eq!(out_tab, SemanticOutcome::Ok);
        assert_eq!(eff_tab, SideEffect::RefreshFiles);
        let (_, eff_copy) =
            handle_semantic_act_with_effect(&mut st, ID_EXP_COPY, SemanticAction::Invoke);
        assert_eq!(eff_copy, SideEffect::CopyIcs);
        let (_, eff_save) =
            handle_semantic_act_with_effect(&mut st, ID_EXP_SAVE, SemanticAction::Invoke);
        assert_eq!(eff_save, SideEffect::SaveNow);
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_SCROLL_DOWN, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_SCROLL_UP, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_PREVIEW_DOC, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        build_semantic_tree(&st).assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_v3_commands_scroll_adjust_and_set_value_fallback() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        let tree = build_semantic_tree(&st);
        let ctl = tree.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DayPlan Control");
        assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);
        assert_ne!(tree.find(ID_TASK_SCROLL).unwrap().states & CAP_SCROLL, 0);

        // Scroll on task list & Adjust on detail duration
        assert_eq!(
            handle_semantic_act(&mut st, ID_TASK_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_DETAIL_INC_DUR, SemanticAction::Adjust("=90")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_task().unwrap().duration_min, 90);

        // Focus clock slider Adjust & SetValue, picker Scroll
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_FOCUS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_OUT_FOCUS_CLOCK, SemanticAction::Adjust("=40")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pomodoro.focus_min, 40);
        assert_eq!(
            handle_semantic_act(&mut st, ID_OUT_FOCUS_CLOCK, SemanticAction::Adjust("+5")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.pomodoro.focus_min, 45);
        assert_eq!(
            handle_semantic_act(&mut st, ID_FOCUS_PICK_SCROLL, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );

        // Export preview Scroll
        assert_eq!(
            handle_semantic_act(&mut st, ID_TAB_EXPORT, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_PREVIEW_DOC, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert!(st.ics_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut st, ID_EXP_PREVIEW_DOC, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.ics_scroll, 0);

        // Exercise EVERY command verb on NID_APP_CTL
        assert_eq!(COMMANDS.len(), 37);
        let cmds: &[(&str, SideEffect)] = &[
            ("tab planner", SideEffect::None),
            ("date 2026-12-26", SideEffect::None),
            ("date today", SideEffect::None),
            ("month next", SideEffect::None),
            ("month prev", SideEffect::None),
            ("filter open", SideEffect::None),
            ("filter all", SideEffect::None),
            ("draft.time 16:00", SideEffect::None),
            ("draft.priority high", SideEffect::None),
            ("draft.category dev", SideEffect::None),
            ("task.add \"Ship Semantic v3\" time=16:30 prio=high cat=dev", SideEffect::None),
            ("task.select down", SideEffect::None),
            ("task.toggle", SideEffect::None),
            ("task.priority low", SideEffect::None),
            ("task.category study", SideEffect::None),
            ("task.time 11:00", SideEffect::None),
            ("task.duration +30", SideEffect::None),
            ("task.scroll top", SideEffect::None),
            ("task.focus 0 open", SideEffect::None),
            ("tab planner", SideEffect::None),
            ("task.reschedule +1", SideEffect::None),
            ("task.delete 0", SideEffect::None),
            ("pomo.toggle", SideEffect::SyncClock),
            ("pomo.reset", SideEffect::None),
            ("pomo.skip", SideEffect::None),
            ("pomo.phase focus", SideEffect::None),
            ("pomo.preset sprint", SideEffect::None),
            ("pomo.duration =20", SideEffect::None),
            ("pomo.log", SideEffect::None),
            ("tab export", SideEffect::RefreshFiles),
            ("ics.scope month", SideEffect::None),
            ("ics.vevent off", SideEffect::None),
            ("ics.vevent on", SideEffect::None),
            ("ics.vtodo toggle", SideEffect::None),
            ("ics.done off", SideEffect::None),
            ("ics.scroll down", SideEffect::None),
            ("export_ics", SideEffect::ExportIcs),
            ("copy_ics", SideEffect::CopyIcs),
            ("save", SideEffect::SaveNow),
            ("reset_sample", SideEffect::None),
            ("help", SideEffect::None),
            ("schema", SideEffect::None),
            ("status", SideEffect::None),
        ];
        for &(cmd, expected_eff) in cmds {
            let (out, eff) = handle_semantic_act_with_effect(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command(cmd),
            );
            assert_eq!(out, SemanticOutcome::Ok, "command failed: {cmd}");
            assert_eq!(eff, expected_eff, "wrong side effect for: {cmd}");
        }

        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tab focus")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, ViewTab::Focus);

        // Malformed commands return Unsupported cleanly
        for bad in ["", "unknown", "tab bad", "date invalid", "filter bad", "pomo.preset ultra", "ics.scope week"] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }
        build_semantic_tree(&st).assert_valid_v3(WIDTH as i32, HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_bounded_and_redacted_contract() {
        let mut st = PlannerState::with_sample_data(DEFAULT_TODAY);
        let tree = build_semantic_tree(&st);
        let mut logger = core::mem::replace(&mut st.sem_log, SemanticLogger::new("dayplan"));

        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("pomo.preset deep")),
            &mut logger,
            2000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.pomodoro.focus_min, 50);
        assert_eq!(logger.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(logger.last().unwrap().target, "DayPlan Control");

        assert_logger_bounded_and_redacted(&mut logger);
        st.sem_log = logger;
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_disk() {
        let st = PlannerState::with_sample_data(DEFAULT_TODAY);
        let js = schema_json(&st);
        assert!(js.len() <= SCHEMA_JSON_MAX, "schema exceeds 8 KiB: {}", js.len());
        validate_json(&js).expect("schema_json must be valid JSON");
        assert!(js.contains("\"app_id\":\"dayplan\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(js.contains(&needle), "schema missing verb {}", cmd.verb);
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("disk semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(disk, js, "semantic.schema.json out of sync with schema_json()");
    }
}
