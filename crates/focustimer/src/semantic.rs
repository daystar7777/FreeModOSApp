//! FocusTimer OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` router.
//! Exposes 53 interactive labeled controls + 9 live telemetry labels (62 total nodes <= 96),
//! every node strictly in-bounds and pairwise non-overlapping.

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::FocusDoc;
use crate::export;
use crate::layout::{self, VISIBLE_SESSION_ROWS};
use crate::model::{
    date_for_day, format_hours_mins, format_hours_tenth, format_mmss, heatmap_level,
    weekday_name, FocusField, TimerMode, HEATMAP_DAYS, HEATMAP_WEEKS, MAX_DAILY_GOAL,
    MAX_DURATION_SECS, MIN_DAILY_GOAL, MIN_DURATION_SECS, PROJECTS, PROJECT_COUNT,
};

// Stable unique non-zero semantic node IDs
pub const NID_SAVE: u32 = 10;
pub const NID_LOAD: u32 = 11;
pub const NID_DEMO: u32 = 12;
pub const NID_UNDO: u32 = 13;
pub const NID_REDO: u32 = 14;
pub const NID_QUICK_15: u32 = 15;
pub const NID_QUICK_25: u32 = 16;
pub const NID_EXPORT_CSV: u32 = 17;
pub const NID_EXPORT_MD: u32 = 18;
pub const NID_EXPORT_PDF: u32 = 19;
pub const NID_HEADER_STREAK: u32 = 20;

pub const NID_MODE_BASE: u32 = 30; // 30..=33 (4 Pomodoro modes)
pub const NID_TIMER_DISPLAY: u32 = 34;
pub const NID_DUR_MINUS: u32 = 35;
pub const NID_START_PAUSE: u32 = 36;
pub const NID_RESET: u32 = 37;
pub const NID_DUR_PLUS: u32 = 38;
pub const NID_COMPLETE_LOG: u32 = 39;
pub const NID_TASK_INPUT: u32 = 40;

pub const NID_GOAL_LABEL: u32 = 42;
pub const NID_GOAL_MINUS: u32 = 43;
pub const NID_GOAL_PLUS: u32 = 44;

pub const NID_KPI_STREAK: u32 = 50;
pub const NID_KPI_BEST: u32 = 51;
pub const NID_KPI_WEEK_HRS: u32 = 52;
pub const NID_KPI_TOTAL_SESS: u32 = 53;

pub const NID_HEATMAP_WK_BASE: u32 = 60; // 60..=71 (12 weeks)
pub const NID_HEATMAP_INFO: u32 = 72;

pub const NID_WEEKBAR_BASE: u32 = 74; // 74..=80 (last 7 days)

pub const NID_PROJECT_BASE: u32 = 82; // 82..=86 (5 projects)

pub const NID_SESS_PREV: u32 = 88;
pub const NID_SESS_NEXT: u32 = 89;
pub const NID_DEL_LAST: u32 = 90;
pub const NID_SESS_ROW_BASE: u32 = 91; // 91..=94 (up to 4 visible session rows)

pub const NID_STATUS: u32 = 99;

/// Build the bounded (`<= 96` nodes, pairwise non-overlapping) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &FocusDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 1. Toolbar (10 interactive buttons + 1 live streak/goal label)
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save History JSON (Ctrl+S)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load History JSON", true, false);
    tree.button(NID_DEMO, layout::demo_btn_rect(), "Reload Focus Showcase", true, false);
    tree.button(NID_UNDO, layout::undo_btn_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_btn_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_QUICK_15, layout::quick_15_rect(), "Quick Log +15m Focus", true, false);
    tree.button(NID_QUICK_25, layout::quick_25_rect(), "Quick Log +25m Focus", true, false);
    tree.button(NID_EXPORT_CSV, layout::export_csv_rect(), "Export Timesheet CSV", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Weekly Markdown", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export A4 PDF Report", true, false);

    let hdr_val = format!(
        "Streak {}d | Today {}/{}",
        doc.current_streak(),
        doc.today_focus_sessions(),
        doc.daily_goal
    );
    tree.label_val(NID_HEADER_STREAK, layout::header_streak_rect(), "Focus Summary", &hdr_val);

    // 2. Pomodoro Focus Card (10 interactive controls + 1 live readout label)
    for (i, mode) in TimerMode::ALL.iter().copied().enumerate() {
        let lbl = format!("Mode: {} ({}m)", mode.label(), mode.default_secs() / 60);
        tree.tab(
            NID_MODE_BASE + i as u32,
            layout::mode_tab_rect(i),
            &lbl,
            doc.mode == mode,
            false,
        );
    }

    let timer_val = format!(
        "{} / {} ({}, {})",
        format_mmss(doc.remaining_secs),
        format_mmss(doc.duration_secs),
        doc.mode.label(),
        if doc.running { "Running" } else { "Paused" }
    );
    tree.label_val(NID_TIMER_DISPLAY, layout::timer_display_rect(), "Pomodoro Timer", &timer_val);

    tree.button(
        NID_DUR_MINUS,
        layout::dur_minus_rect(),
        "Decrease Duration -5m",
        doc.duration_secs > MIN_DURATION_SECS,
        false,
    );
    let sp_lbl = if doc.running {
        "Pause Timer (Space)"
    } else {
        "Start Timer (Space)"
    };
    tree.button(NID_START_PAUSE, layout::start_pause_rect(), sp_lbl, true, doc.running);
    tree.button(NID_RESET, layout::reset_btn_rect(), "Reset Timer (R)", true, false);
    tree.button(
        NID_DUR_PLUS,
        layout::dur_plus_rect(),
        "Increase Duration +5m",
        doc.duration_secs < MAX_DURATION_SECS,
        false,
    );
    tree.button(
        NID_COMPLETE_LOG,
        layout::complete_log_rect(),
        "Complete & Log Now (Enter)",
        true,
        false,
    );
    tree.textbox(
        NID_TASK_INPUT,
        layout::task_input_rect(),
        "Current Task Note",
        &doc.task_note,
        doc.focus == FocusField::TaskNote,
    );

    // 3. Daily Goal Card (2 interactive buttons + 1 label)
    let goal_val = format!(
        "{} / {} sessions ({}m today, {}%)",
        doc.today_focus_sessions(),
        doc.daily_goal,
        doc.today_focus_minutes(),
        doc.daily_goal_pct()
    );
    tree.label_val(NID_GOAL_LABEL, layout::goal_label_rect(), "Daily Focus Goal", &goal_val);
    tree.button(
        NID_GOAL_MINUS,
        layout::goal_minus_rect(),
        "Decrease Daily Goal",
        doc.daily_goal > MIN_DAILY_GOAL,
        false,
    );
    tree.button(
        NID_GOAL_PLUS,
        layout::goal_plus_rect(),
        "Increase Daily Goal",
        doc.daily_goal < MAX_DAILY_GOAL,
        false,
    );

    // 4. Right KPI Cards (4 readout labels)
    tree.label_val(
        NID_KPI_STREAK,
        layout::kpi_card_rect(0),
        "Current Streak",
        &format!("{} days", doc.current_streak()),
    );
    tree.label_val(
        NID_KPI_BEST,
        layout::kpi_card_rect(1),
        "Best Streak",
        &format!("{} days", doc.best_streak()),
    );
    tree.label_val(
        NID_KPI_WEEK_HRS,
        layout::kpi_card_rect(2),
        "7-Day Focus",
        &format_hours_tenth(doc.seven_day_minutes()),
    );
    tree.label_val(
        NID_KPI_TOTAL_SESS,
        layout::kpi_card_rect(3),
        "Total Sessions",
        &format!("{}", doc.total_sessions()),
    );

    // 5. 12-Week Heatmap (12 interactive week columns + 1 selection info label)
    let sel_wk = doc.selected_day / 7;
    for wk in 0..HEATMAP_WEEKS {
        let wk_mins: u32 = (wk * 7..wk * 7 + 7).map(|d| doc.day_minutes(d)).sum();
        let lbl = format!("Heatmap Week {} ({})", wk + 1, format_hours_mins(wk_mins));
        tree.button(
            NID_HEATMAP_WK_BASE + wk as u32,
            layout::heatmap_col_rect(wk),
            &lbl,
            true,
            sel_wk == wk,
        );
    }
    let sd = doc.selected_day;
    let smins = doc.day_minutes(sd);
    let hm_info = format!(
        "{} ({}): {}m, {} sess, Lv{}",
        date_for_day(sd).iso_string(),
        weekday_name(sd),
        smins,
        doc.day_sessions(sd),
        heatmap_level(smins)
    );
    tree.label_val(NID_HEATMAP_INFO, layout::heatmap_info_rect(), "Heatmap Day", &hm_info);

    // 6. Last 7 Days Bar Chart (7 interactive day buttons)
    for i in 0..7 {
        let day_idx = HEATMAP_DAYS - 7 + i;
        let mins = doc.day_minutes(day_idx);
        let lbl = format!(
            "Day {} ({}): {}m",
            weekday_name(day_idx),
            date_for_day(day_idx).short_md(),
            mins
        );
        tree.button(
            NID_WEEKBAR_BASE + i as u32,
            layout::weekbar_rect(i),
            &lbl,
            true,
            doc.selected_day == day_idx,
        );
    }

    // 7. 5 Multi-Project Buttons
    for (i, proj) in PROJECTS.iter().enumerate() {
        let mins = doc.project_minutes(i);
        let pct = doc.project_share_pct(i);
        let lbl = format!("Project: {} ({}, {}%)", proj.name, format_hours_mins(mins), pct);
        tree.button(
            NID_PROJECT_BASE + i as u32,
            layout::project_row_rect(i),
            &lbl,
            true,
            doc.active_project == i,
        );
    }

    // 8. Recent Sessions Header Controls + Visible Session Rows (3 + up to 4 interactive)
    let can_prev = doc.session_scroll > 0;
    let can_next = doc.session_scroll + VISIBLE_SESSION_ROWS < doc.sessions.len();
    tree.button(NID_SESS_PREV, layout::sess_prev_rect(), "Previous Sessions", can_prev, false);
    tree.button(NID_SESS_NEXT, layout::sess_next_rect(), "Next Sessions", can_next, false);
    tree.button(
        NID_DEL_LAST,
        layout::del_last_rect(),
        "Delete Last Session",
        !doc.sessions.is_empty(),
        false,
    );

    let vis = doc.visible_session_entries();
    for (r, entry) in vis.iter().enumerate() {
        let proj = PROJECTS[entry.project_idx.min(PROJECT_COUNT - 1)].short_name;
        let lbl = format!(
            "{} {} [{}] {}m",
            date_for_day(entry.day_idx).short_md(),
            entry.time_hm,
            proj,
            entry.duration_min
        );
        let val = format!("{} ({})", entry.task, entry.mode.short_tag());
        let selected = doc.selected_session_id == Some(entry.id);
        tree.list_item(
            NID_SESS_ROW_BASE + r as u32,
            layout::session_row_rect(r),
            &lbl,
            &val,
            selected,
        );
    }

    // 9. Status Bar Readout
    tree.label_val(NID_STATUS, layout::status_label_rect(), "Status", &doc.status);

    tree
}

/// Route an incoming `OP_SEMANTIC_ACT` (`SemanticAction`) directly to `FocusDoc` state.
pub fn handle_semantic_act<F: FsBackend>(
    doc: &mut FocusDoc,
    fs: &mut F,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(
        action,
        SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle
    );

    match node_id {
        NID_SAVE if is_click => {
            if let Err(e) = export::save_history_json(doc, fs) {
                doc.status = format!("Save failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = export::load_history_json(doc, fs) {
                doc.status = format!("Load failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_QUICK_15 if is_click => {
            doc.quick_log(15);
            SemanticOutcome::Ok
        }
        NID_QUICK_25 if is_click => {
            doc.quick_log(25);
            SemanticOutcome::Ok
        }
        NID_EXPORT_CSV if is_click => {
            if let Err(e) = export::save_timesheet_csv(doc, fs) {
                doc.status = format!("CSV export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = export::save_weekly_markdown(doc, fs) {
                doc.status = format!("Markdown export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = export::save_summary_pdf(doc, fs) {
                doc.status = format!("PDF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        id if (NID_MODE_BASE..NID_MODE_BASE + 4).contains(&id) && is_click => {
            doc.set_mode(TimerMode::from_index((id - NID_MODE_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_DUR_MINUS if is_click => {
            doc.adjust_duration_minutes(-5);
            SemanticOutcome::Ok
        }
        NID_START_PAUSE if is_click => {
            doc.toggle_running();
            SemanticOutcome::Ok
        }
        NID_RESET if is_click => {
            doc.reset_timer();
            SemanticOutcome::Ok
        }
        NID_DUR_PLUS if is_click => {
            doc.adjust_duration_minutes(5);
            SemanticOutcome::Ok
        }
        NID_COMPLETE_LOG if is_click => {
            doc.complete_and_log();
            SemanticOutcome::Ok
        }
        NID_TASK_INPUT => match action {
            SemanticAction::SetValue(text) => {
                doc.set_task_note(text);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::TaskNote;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_GOAL_MINUS if is_click => {
            doc.adjust_daily_goal(-1);
            SemanticOutcome::Ok
        }
        NID_GOAL_PLUS if is_click => {
            doc.adjust_daily_goal(1);
            SemanticOutcome::Ok
        }
        id if (NID_HEATMAP_WK_BASE..NID_HEATMAP_WK_BASE + HEATMAP_WEEKS as u32).contains(&id)
            && is_click =>
        {
            doc.select_week((id - NID_HEATMAP_WK_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_WEEKBAR_BASE..NID_WEEKBAR_BASE + 7).contains(&id) && is_click => {
            let offset = (id - NID_WEEKBAR_BASE) as usize;
            doc.select_day(HEATMAP_DAYS - 7 + offset);
            SemanticOutcome::Ok
        }
        id if (NID_PROJECT_BASE..NID_PROJECT_BASE + PROJECT_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.select_project((id - NID_PROJECT_BASE) as usize);
            SemanticOutcome::Ok
        }
        NID_SESS_PREV if is_click => {
            doc.scroll_sessions(-1);
            SemanticOutcome::Ok
        }
        NID_SESS_NEXT if is_click => {
            doc.scroll_sessions(1);
            SemanticOutcome::Ok
        }
        NID_DEL_LAST if is_click => {
            doc.delete_last_session();
            SemanticOutcome::Ok
        }
        id if (NID_SESS_ROW_BASE..NID_SESS_ROW_BASE + VISIBLE_SESSION_ROWS as u32).contains(&id)
            && is_click =>
        {
            let row = (id - NID_SESS_ROW_BASE) as usize;
            if doc.select_visible_session(row) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
