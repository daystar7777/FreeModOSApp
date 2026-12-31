//! FocusTimer OS-Native Semantic Control v3 tree builder (`<= 96` nodes, pairwise
//! non-overlapping rects, reserved `NID_APP_CTL` `id=1`, `CAP_*` bits, `Role::Slider`
//! duration & daily goal sliders, `Role::ScrollArea` session log parent, declarative
//! `COMMANDS` + `schema_json`) and `OP_SEMANTIC_ACT` router.

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    LogActor, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{
    now_ms, FocusDoc, CSV_EXPORT_PATH, HISTORY_JSON_PATH, MD_EXPORT_PATH, PDF_EXPORT_PATH,
};
use crate::export;
use crate::layout::{self, APP_CTL_RECT, VISIBLE_SESSION_ROWS};
use crate::model::{
    date_for_day, format_hours_mins, format_hours_tenth, format_mmss, heatmap_level,
    weekday_name, FocusField, TimerMode, HEATMAP_DAYS, HEATMAP_WEEKS, MAX_DAILY_GOAL,
    MAX_DURATION_SECS, MIN_DAILY_GOAL, MIN_DURATION_SECS, PROJECTS, PROJECT_COUNT, TODAY_IDX,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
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
pub const NID_DURATION_SLIDER: u32 = 41;

pub const NID_GOAL_LABEL: u32 = 42;
pub const NID_GOAL_MINUS: u32 = 43;
pub const NID_GOAL_PLUS: u32 = 44;
pub const NID_GOAL_SLIDER: u32 = 45;

pub const NID_KPI_STREAK: u32 = 50;
pub const NID_KPI_BEST: u32 = 51;
pub const NID_KPI_WEEK_HRS: u32 = 52;
pub const NID_KPI_TOTAL_SESS: u32 = 53;

pub const NID_HEATMAP_WK_BASE: u32 = 60; // 60..=71 (12 weeks)
pub const NID_HEATMAP_INFO: u32 = 72;

pub const NID_WEEKBAR_BASE: u32 = 74; // 74..=80 (last 7 days)

pub const NID_PROJECT_BASE: u32 = 82; // 82..=86 (5 projects)

pub const NID_SESS_SCROLL: u32 = 87;
pub const NID_SESS_PREV: u32 = 88;
pub const NID_SESS_NEXT: u32 = 89;
pub const NID_DEL_LAST: u32 = 90;
pub const NID_SESS_ROW_BASE: u32 = 91; // 91..=94 (up to 4 visible session rows)

pub const NID_STATUS: u32 = 99;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "start",
        args: "",
        summary: "Start or resume Pomodoro countdown timer",
    },
    CommandSpec {
        verb: "pause",
        args: "",
        summary: "Pause running Pomodoro countdown timer",
    },
    CommandSpec {
        verb: "toggle",
        args: "",
        summary: "Toggle timer running or paused state",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset timer to full phase duration",
    },
    CommandSpec {
        verb: "skip",
        args: "",
        summary: "Skip to next Pomodoro phase (Focus <-> Break)",
    },
    CommandSpec {
        verb: "preset",
        args: "<focus|deep_work|short_break|long_break>",
        summary: "Switch Pomodoro timer preset mode",
    },
    CommandSpec {
        verb: "duration",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust or set timer duration in minutes (5..120)",
    },
    CommandSpec {
        verb: "goal",
        args: "<+N|-N|=N|min|max>",
        summary: "Adjust or set daily focus session goal (4..12)",
    },
    CommandSpec {
        verb: "task",
        args: "<TEXT>",
        summary: "Set active focus task note",
    },
    CommandSpec {
        verb: "project",
        args: "<0..4|name>",
        summary: "Select active focus tracking project",
    },
    CommandSpec {
        verb: "complete",
        args: "",
        summary: "Complete current session and log to project",
    },
    CommandSpec {
        verb: "log",
        args: "[minutes] [task=<TEXT>]",
        summary: "Quick-log a focus session (default 25m)",
    },
    CommandSpec {
        verb: "delete_last",
        args: "",
        summary: "Delete selected or most recent session entry",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last session or daily goal mutation",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone change",
    },
    CommandSpec {
        verb: "day",
        args: "<0..83|today>",
        summary: "Inspect a day on the 12-week focus heatmap",
    },
    CommandSpec {
        verb: "week",
        args: "<1..12>",
        summary: "Inspect a week column on the 12-week heatmap",
    },
    CommandSpec {
        verb: "sessions.scroll",
        args: "<up|down|page_up|page_down|top|bottom>",
        summary: "Scroll recent sessions log",
    },
    CommandSpec {
        verb: "sessions.select",
        args: "<row>",
        summary: "Select a visible recent session row",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save focus history JSON to appdata",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load focus history JSON from appdata",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Reload 12-week focus showcase dataset",
    },
    CommandSpec {
        verb: "export",
        args: "<csv|md|pdf>",
        summary: "Export timesheet CSV, Markdown, or A4 PDF",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available FocusTimer commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full timer, streak, goal & project status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for FocusTimer.
pub fn schema_json(doc: &FocusDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("focustimer", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Replay entries from `src` into `dst` (used when bridging `dispatch_semantic_act_logged`
/// with domain handlers that write into `doc.sem_log`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            e.act_id,
            e.kind,
            e.level,
            e.actor,
            e.sensitive,
            e.no_coalesce,
            &e.verb,
            &e.target,
            if e.sensitive { "" } else { &e.detail },
        );
    }
}

/// Build the bounded (`<= 96` nodes, pairwise non-overlapping) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &FocusDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} {}/{} {} | {} | Goal {}/{} | Streak {}d",
        doc.mode.label(),
        format_mmss(doc.remaining_secs),
        format_mmss(doc.duration_secs),
        if doc.running { "RUN" } else { "PAUSED" },
        PROJECTS[doc.active_project].short_name,
        doc.today_focus_sessions(),
        doc.daily_goal,
        doc.current_streak()
    );
    tree.app_control(APP_CTL_RECT, "FocusTimer Control", &ctl_summary);

    // 1. Toolbar (10 interactive buttons + 1 live streak/goal label)
    tree.button(
        NID_SAVE,
        layout::save_btn_rect(),
        "Save History JSON (Ctrl+S)",
        true,
        false,
    );
    tree.button(
        NID_LOAD,
        layout::load_btn_rect(),
        "Load History JSON",
        true,
        false,
    );
    tree.button(
        NID_DEMO,
        layout::demo_btn_rect(),
        "Reload Focus Showcase",
        true,
        false,
    );
    tree.button(
        NID_UNDO,
        layout::undo_btn_rect(),
        "Undo (Ctrl+Z)",
        doc.can_undo(),
        false,
    );
    tree.button(
        NID_REDO,
        layout::redo_btn_rect(),
        "Redo (Ctrl+Y)",
        doc.can_redo(),
        false,
    );
    tree.button(
        NID_QUICK_15,
        layout::quick_15_rect(),
        "Quick Log +15m Focus",
        true,
        false,
    );
    tree.button(
        NID_QUICK_25,
        layout::quick_25_rect(),
        "Quick Log +25m Focus",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_CSV,
        layout::export_csv_rect(),
        "Export Timesheet CSV",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_MD,
        layout::export_md_rect(),
        "Export Weekly Markdown",
        true,
        false,
    );
    tree.button(
        NID_EXPORT_PDF,
        layout::export_pdf_rect(),
        "Export A4 PDF Report",
        true,
        false,
    );

    let hdr_val = format!(
        "Streak {}d | Today {}/{}",
        doc.current_streak(),
        doc.today_focus_sessions(),
        doc.daily_goal
    );
    tree.label_val(
        NID_HEADER_STREAK,
        layout::header_streak_rect(),
        "Focus Summary",
        &hdr_val,
    );

    // 2. Pomodoro Focus Card (11 interactive controls + 1 live readout label)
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
    tree.label_val(
        NID_TIMER_DISPLAY,
        layout::timer_display_rect(),
        "Pomodoro Timer",
        &timer_val,
    );

    let dur_slider_val = format!(
        "{}m ({}..{}m)",
        doc.duration_secs / 60,
        MIN_DURATION_SECS / 60,
        MAX_DURATION_SECS / 60
    );
    tree.slider(
        NID_DURATION_SLIDER,
        layout::duration_slider_rect(),
        "Timer Duration Slider",
        &dur_slider_val,
        true,
        false,
    );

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
    tree.button(
        NID_START_PAUSE,
        layout::start_pause_rect(),
        sp_lbl,
        true,
        doc.running,
    );
    tree.button(
        NID_RESET,
        layout::reset_btn_rect(),
        "Reset Timer (R)",
        true,
        false,
    );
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

    // 3. Daily Goal Card (2 buttons + 1 Slider + 1 label)
    let goal_val = format!(
        "{} / {} sessions ({}m today, {}%)",
        doc.today_focus_sessions(),
        doc.daily_goal,
        doc.today_focus_minutes(),
        doc.daily_goal_pct()
    );
    tree.label_val(
        NID_GOAL_LABEL,
        layout::goal_label_rect(),
        "Daily Focus Goal",
        &goal_val,
    );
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
    tree.slider(
        NID_GOAL_SLIDER,
        layout::goal_bar_rect(),
        "Daily Goal Slider",
        &format!(
            "{} sessions ({}..{}, {}%)",
            doc.daily_goal,
            MIN_DAILY_GOAL,
            MAX_DAILY_GOAL,
            doc.daily_goal_pct()
        ),
        true,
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
    tree.label_val(
        NID_HEATMAP_INFO,
        layout::heatmap_info_rect(),
        "Heatmap Day",
        &hm_info,
    );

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
        let lbl = format!(
            "Project: {} ({}, {}%)",
            proj.name,
            format_hours_mins(mins),
            pct
        );
        tree.button(
            NID_PROJECT_BASE + i as u32,
            layout::project_row_rect(i),
            &lbl,
            true,
            doc.active_project == i,
        );
    }

    // 8. Recent Sessions ScrollArea Parent + Header Controls + Visible Session Rows
    let vis = doc.visible_session_entries();
    let scroll_val = if doc.sessions.is_empty() {
        String::from("0/0 sessions")
    } else {
        format!(
            "{}-{}/{}",
            doc.session_scroll + 1,
            doc.session_scroll + vis.len(),
            doc.sessions.len()
        )
    };
    tree.scrollarea(
        NID_SESS_SCROLL,
        layout::sessions_scroll_rect(),
        "Recent Sessions Log",
        &scroll_val,
    );

    let can_prev = doc.session_scroll > 0;
    let can_next = doc.session_scroll + VISIBLE_SESSION_ROWS < doc.sessions.len();
    tree.button(
        NID_SESS_PREV,
        layout::sess_prev_rect(),
        "Previous Sessions",
        can_prev,
        false,
    );
    tree.button(
        NID_SESS_NEXT,
        layout::sess_next_rect(),
        "Next Sessions",
        can_next,
        false,
    );
    tree.button(
        NID_DEL_LAST,
        layout::del_last_rect(),
        "Delete Last Session",
        !doc.sessions.is_empty(),
        false,
    );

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
        tree.list_item_in(
            NID_SESS_ROW_BASE + r as u32,
            NID_SESS_SCROLL,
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

fn parse_mode_arg(s: &str) -> Option<TimerMode> {
    let t = s.trim();
    if let Some(m) = TimerMode::from_id_str(t) {
        return Some(m);
    }
    if t.eq_ignore_ascii_case("deep") || t.eq_ignore_ascii_case("deepwork") || t == "1" {
        return Some(TimerMode::DeepWork);
    }
    if t.eq_ignore_ascii_case("short") || t.eq_ignore_ascii_case("shortbreak") || t == "2" {
        return Some(TimerMode::ShortBreak);
    }
    if t.eq_ignore_ascii_case("long") || t.eq_ignore_ascii_case("longbreak") || t == "3" {
        return Some(TimerMode::LongBreak);
    }
    if t == "0" {
        return Some(TimerMode::Focus);
    }
    None
}

fn parse_project_arg(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < PROJECT_COUNT).then_some(idx);
    }
    let low = t.to_ascii_lowercase();
    PROJECTS.iter().position(|p| {
        p.name.to_ascii_lowercase().contains(&low)
            || p.short_name.to_ascii_lowercase().contains(&low)
    })
}

fn handle_command<F: FsBackend>(doc: &mut FocusDoc, fs: &mut F, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.empty", "focustimer", "empty command");
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "start") {
        doc.set_running(true);
        doc.sem_log.log_state(
            now_ms(),
            "timer.start",
            doc.mode.id_str(),
            &format_mmss(doc.remaining_secs),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "pause") {
        doc.set_running(false);
        doc.sem_log.log_state(
            now_ms(),
            "timer.pause",
            doc.mode.id_str(),
            &format_mmss(doc.remaining_secs),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "toggle") {
        doc.toggle_running();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "reset") {
        doc.reset_timer();
        doc.sem_log.log_state(
            now_ms(),
            "timer.reset",
            doc.mode.id_str(),
            &format_mmss(doc.duration_secs),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "skip") {
        doc.skip_phase();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "preset") {
        let spec = parse_kv_arg(args, "mode").unwrap_or(args);
        let Some(mode) = parse_mode_arg(spec) else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "preset", spec, "unknown timer mode");
            return SemanticOutcome::Unsupported;
        };
        doc.set_mode(mode);
        doc.sem_log
            .log_state(now_ms(), "timer.preset", mode.id_str(), &format_mmss(doc.duration_secs));
        SemanticOutcome::Ok
    } else if verb_eq(verb, "duration") {
        let cur_min = (doc.duration_secs / 60) as i32;
        let Some(next) = parse_adjust_delta(
            args,
            cur_min,
            5,
            (MIN_DURATION_SECS / 60) as i32,
            (MAX_DURATION_SECS / 60) as i32,
        ) else {
            doc.sem_log
                .log_error(now_ms(), NID_DURATION_SLIDER, "duration", args, "invalid minutes");
            return SemanticOutcome::Unsupported;
        };
        doc.set_duration_minutes(next as u32);
        doc.sem_log.log_state(
            now_ms(),
            "timer.duration",
            "duration",
            &format!("{}m", doc.duration_secs / 60),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "goal") {
        let Some(next) = parse_adjust_delta(
            args,
            doc.daily_goal as i32,
            1,
            MIN_DAILY_GOAL as i32,
            MAX_DAILY_GOAL as i32,
        ) else {
            doc.sem_log
                .log_error(now_ms(), NID_GOAL_SLIDER, "goal", args, "invalid goal");
            return SemanticOutcome::Unsupported;
        };
        doc.set_daily_goal(next as u32);
        doc.sem_log.log_state(
            now_ms(),
            "goal.set",
            "daily_goal",
            &format!("{}", doc.daily_goal),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "task") {
        let note = parse_kv_arg(args, "note").unwrap_or(args);
        if note.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_task_note(note);
        doc.sem_log
            .log_state(now_ms(), "task.set", "task_note", &doc.task_note);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "project") {
        let Some(idx) = parse_project_arg(args) else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "project", args, "unknown project");
            return SemanticOutcome::Unsupported;
        };
        doc.select_project(idx);
        doc.sem_log
            .log_state(now_ms(), "project.select", PROJECTS[idx].short_name, "active");
        SemanticOutcome::Ok
    } else if verb_eq(verb, "complete") {
        doc.complete_and_log();
        doc.sem_log.log_state(
            now_ms(),
            "session.complete",
            PROJECTS[doc.active_project].short_name,
            &format!("{}m", doc.duration_secs / 60),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "log") {
        if let Some(task) = parse_kv_arg(args, "task") {
            if !task.trim().is_empty() {
                doc.set_task_note(task);
            }
        }
        let mins = if let Some(m_str) = parse_kv_arg(args, "min").or_else(|| parse_kv_arg(args, "mins")) {
            let Ok(v) = m_str.parse::<u32>() else {
                return SemanticOutcome::Unsupported;
            };
            v
        } else {
            let (first, _) = parse_command_line(args);
            if first.is_empty() || first.contains('=') {
                25
            } else if let Ok(v) = first.parse::<u32>() {
                v
            } else {
                return SemanticOutcome::Unsupported;
            }
        };
        doc.quick_log(mins);
        doc.sem_log.log_state(
            now_ms(),
            "session.log",
            PROJECTS[doc.active_project].short_name,
            &format!("+{mins}m"),
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "delete_last") {
        if doc.delete_last_session() {
            doc.sem_log
                .log_state(now_ms(), "session.delete", "sessions", "deleted");
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "undo") {
        if doc.undo() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "redo") {
        if doc.redo() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "day") {
        let day_idx = if verb_eq(args, "today") {
            TODAY_IDX
        } else if let Ok(d) = args.trim().parse::<usize>() {
            if d >= HEATMAP_DAYS {
                return SemanticOutcome::Unsupported;
            }
            d
        } else {
            return SemanticOutcome::Unsupported;
        };
        doc.select_day(day_idx);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "week") {
        let Ok(wk1) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if !(1..=HEATMAP_WEEKS).contains(&wk1) {
            return SemanticOutcome::Unsupported;
        }
        doc.select_week(wk1 - 1);
        SemanticOutcome::Ok
    } else if verb_eq(verb, "sessions.scroll") {
        if doc.scroll_sessions_arg(args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "sessions.select") {
        let Ok(row) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if doc.select_visible_session(row) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::NotFound
        }
    } else if verb_eq(verb, "save") {
        match export::save_history_json(doc, fs) {
            Ok(()) => {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "save.json", HISTORY_JSON_PATH, "ok");
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                doc.sem_log
                    .log_error(now_ms(), NID_SAVE, "save.json", HISTORY_JSON_PATH, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "load") {
        match export::load_history_json(doc, fs) {
            Ok(()) => {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "load.json", HISTORY_JSON_PATH, "ok");
                SemanticOutcome::Ok
            }
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                doc.sem_log
                    .log_error(now_ms(), NID_LOAD, "load.json", HISTORY_JSON_PATH, &e);
                SemanticOutcome::Unsupported
            }
        }
    } else if verb_eq(verb, "demo") {
        doc.reload_showcase();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export") {
        let fmt = parse_kv_arg(args, "format").unwrap_or(args);
        if verb_eq(fmt, "csv") {
            match export::save_timesheet_csv(doc, fs) {
                Ok(()) => {
                    doc.sem_log
                        .log_file(now_ms(), LogActor::Agent, "export.csv", CSV_EXPORT_PATH, "ok");
                    SemanticOutcome::Ok
                }
                Err(e) => {
                    doc.status = format!("CSV export failed: {e}");
                    doc.sem_log
                        .log_error(now_ms(), NID_EXPORT_CSV, "export.csv", CSV_EXPORT_PATH, &e);
                    SemanticOutcome::Unsupported
                }
            }
        } else if verb_eq(fmt, "md") || verb_eq(fmt, "markdown") {
            match export::save_weekly_markdown(doc, fs) {
                Ok(()) => {
                    doc.sem_log
                        .log_file(now_ms(), LogActor::Agent, "export.md", MD_EXPORT_PATH, "ok");
                    SemanticOutcome::Ok
                }
                Err(e) => {
                    doc.status = format!("Markdown export failed: {e}");
                    doc.sem_log
                        .log_error(now_ms(), NID_EXPORT_MD, "export.md", MD_EXPORT_PATH, &e);
                    SemanticOutcome::Unsupported
                }
            }
        } else if verb_eq(fmt, "pdf") {
            match export::save_summary_pdf(doc, fs) {
                Ok(()) => {
                    doc.sem_log
                        .log_file(now_ms(), LogActor::Agent, "export.pdf", PDF_EXPORT_PATH, "ok");
                    SemanticOutcome::Ok
                }
                Err(e) => {
                    doc.status = format!("PDF export failed: {e}");
                    doc.sem_log
                        .log_error(now_ms(), NID_EXPORT_PDF, "export.pdf", PDF_EXPORT_PATH, &e);
                    SemanticOutcome::Unsupported
                }
            }
        } else {
            doc.sem_log
                .log_error(now_ms(), NID_APP_CTL, "export", fmt, "expected csv|md|pdf");
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "help") {
        let verbs: String = COMMANDS
            .iter()
            .take(10)
            .map(|c| c.verb)
            .collect::<alloc::vec::Vec<_>>()
            .join(", ");
        doc.status = format!("Commands ({}): {verbs}...", COMMANDS.len());
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let json = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {} B (<= 8192 B)",
            COMMANDS.len(),
            json.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        doc.status = format!(
            "{} {}/{} ({}) | {} | Goal {}/{} | Streak {}d (best {}d) | log:{}",
            doc.mode.label(),
            format_mmss(doc.remaining_secs),
            format_mmss(doc.duration_secs),
            if doc.running { "RUN" } else { "PAUSED" },
            PROJECTS[doc.active_project].name,
            doc.today_focus_sessions(),
            doc.daily_goal,
            doc.current_streak(),
            doc.best_streak(),
            doc.sem_log.len()
        );
        SemanticOutcome::Ok
    } else {
        doc.sem_log
            .log_error(now_ms(), NID_APP_CTL, "cmd.unknown", verb, "unsupported verb");
        SemanticOutcome::Unsupported
    }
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
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                handle_command(doc, fs, cmd)
            }
            SemanticAction::Focus | SemanticAction::Invoke => handle_command(doc, fs, "status"),
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE if is_click => {
            if let Err(e) = export::save_history_json(doc, fs) {
                doc.status = format!("Save failed: {e}");
                doc.sem_log
                    .log_error(now_ms(), NID_SAVE, "save.json", HISTORY_JSON_PATH, &e);
            } else {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "save.json", HISTORY_JSON_PATH, "ok");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            if let Err(e) = export::load_history_json(doc, fs) {
                doc.status = format!("Load failed: {e}");
                doc.sem_log
                    .log_error(now_ms(), NID_LOAD, "load.json", HISTORY_JSON_PATH, &e);
            } else {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "load.json", HISTORY_JSON_PATH, "ok");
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
                doc.sem_log
                    .log_error(now_ms(), NID_EXPORT_CSV, "export.csv", CSV_EXPORT_PATH, &e);
            } else {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "export.csv", CSV_EXPORT_PATH, "ok");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = export::save_weekly_markdown(doc, fs) {
                doc.status = format!("Markdown export failed: {e}");
                doc.sem_log
                    .log_error(now_ms(), NID_EXPORT_MD, "export.md", MD_EXPORT_PATH, &e);
            } else {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "export.md", MD_EXPORT_PATH, "ok");
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            if let Err(e) = export::save_summary_pdf(doc, fs) {
                doc.status = format!("PDF export failed: {e}");
                doc.sem_log
                    .log_error(now_ms(), NID_EXPORT_PDF, "export.pdf", PDF_EXPORT_PATH, &e);
            } else {
                doc.sem_log
                    .log_file(now_ms(), LogActor::Agent, "export.pdf", PDF_EXPORT_PATH, "ok");
            }
            SemanticOutcome::Ok
        }
        id if (NID_MODE_BASE..NID_MODE_BASE + 4).contains(&id) && is_click => {
            doc.set_mode(TimerMode::from_index((id - NID_MODE_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_DURATION_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let cur_min = (doc.duration_secs / 60) as i32;
                let Some(next) = parse_adjust_delta(
                    arg,
                    cur_min,
                    5,
                    (MIN_DURATION_SECS / 60) as i32,
                    (MAX_DURATION_SECS / 60) as i32,
                ) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_duration_minutes(next as u32);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DUR_MINUS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                doc.adjust_duration_minutes(-5);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let cur_min = (doc.duration_secs / 60) as i32;
                let Some(next) = parse_adjust_delta(
                    arg,
                    cur_min,
                    5,
                    (MIN_DURATION_SECS / 60) as i32,
                    (MAX_DURATION_SECS / 60) as i32,
                ) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_duration_minutes(next as u32);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_START_PAUSE if is_click => {
            doc.toggle_running();
            SemanticOutcome::Ok
        }
        NID_RESET if is_click => {
            doc.reset_timer();
            SemanticOutcome::Ok
        }
        NID_DUR_PLUS => match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                doc.adjust_duration_minutes(5);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(arg) => {
                let cur_min = (doc.duration_secs / 60) as i32;
                let Some(next) = parse_adjust_delta(
                    arg,
                    cur_min,
                    5,
                    (MIN_DURATION_SECS / 60) as i32,
                    (MAX_DURATION_SECS / 60) as i32,
                ) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_duration_minutes(next as u32);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        NID_GOAL_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(next) = parse_adjust_delta(
                    arg,
                    doc.daily_goal as i32,
                    1,
                    MIN_DAILY_GOAL as i32,
                    MAX_DAILY_GOAL as i32,
                ) else {
                    return SemanticOutcome::Unsupported;
                };
                doc.set_daily_goal(next as u32);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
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
        NID_SESS_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if doc.scroll_sessions_arg(arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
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
        id if (NID_SESS_ROW_BASE..NID_SESS_ROW_BASE + VISIBLE_SESSION_ROWS as u32).contains(&id) => {
            let row = (id - NID_SESS_ROW_BASE) as usize;
            match action {
                SemanticAction::Invoke
                | SemanticAction::Select
                | SemanticAction::Toggle
                | SemanticAction::Focus => {
                    if doc.select_visible_session(row) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::NotFound
                    }
                }
                SemanticAction::Scroll(arg) => {
                    if doc.scroll_sessions_arg(arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
