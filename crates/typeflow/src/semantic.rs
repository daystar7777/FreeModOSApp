//! OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` handler for TypeFlow.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Every node uses the exact window-local `Rect`s painted by `ui.rs` via `layout.rs`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use app_semantic::{
    parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, Role, SemanticAction,
    SemanticOutcome, SemanticTree, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED,
    ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::drills::{Category, DurationMode, QUICK_TEMPLATES};
use crate::engine::{EditorFocus, SessionPhase, TypeFlowEngine};
use crate::layout::{self, ActiveTab, Hit, DRILL_VISIBLE_ROWS};

// ── Stable Semantic Node IDs (NID_APP_CTL = 1 is reserved) ────────────────
// 10..29: Top-level tabs & navigation
pub const NODE_TAB_PRACTICE: u32 = 10;
pub const NODE_TAB_ANALYTICS: u32 = 11;
pub const NODE_TAB_DRILLS: u32 = 12;

// 30..59: Toolbar, mode selectors, toggles, templates & action buttons
pub const NODE_HEADER_RESET: u32 = 30;
pub const NODE_CAT_BASE: u32 = 31; // 31=Prose, 32=Rust, 33=Python, 34=Custom
pub const NODE_DUR_BASE: u32 = 35; // 35=15s, 36=30s, 37=60s, 38=Full
pub const NODE_TOGGLE_PUNCT: u32 = 39;
pub const NODE_PREV_SNIPPET: u32 = 40;
pub const NODE_NEXT_SNIPPET: u32 = 41;
pub const NODE_RESTART_BTN: u32 = 42;
pub const NODE_QUICK_PRIMARY: u32 = 43;
pub const NODE_QUICK_SECONDARY: u32 = 44;

pub const NODE_CLEAR_STATS: u32 = 45;

pub const NODE_DRILL_FILTER_BASE: u32 = 46; // 46=All, 47=Prose, 48=Rust, 49=Python, 50=Custom
pub const NODE_TEMPLATE_BASE: u32 = 51; // 51..=53 quick templates
pub const NODE_SAVE_CUSTOM: u32 = 54;
pub const NODE_PRACTICE_DRILL: u32 = 55;
pub const NODE_NEW_CUSTOM: u32 = 56;

// 60..79: Interactive documents & textboxes
pub const NODE_TYPING_AREA: u32 = 60;
pub const NODE_EDITOR_TITLE: u32 = 61;
pub const NODE_EDITOR_BODY: u32 = 62;

// 80..119: Visible list items
pub const NODE_HISTORY_ROW_BASE: u32 = 80; // 80..=85 (up to 6 recent sessions)
pub const NODE_DRILL_ROW_BASE: u32 = 90; // 90..=98 (up to 9 visible drills)

// 120..139: Live telemetry, sliders, scrollareas, previews & status readouts
pub const NODE_HEADER_PB: u32 = 120;
pub const NODE_HEADER_RUNS: u32 = 121;
pub const NODE_STATUS_BAR: u32 = 122;

pub const NODE_SNIPPET_COUNTER: u32 = 123;
pub const NODE_KPI_WPM: u32 = 124;
pub const NODE_KPI_ACCURACY: u32 = 125;
pub const NODE_KPI_TIMER: u32 = 126;
pub const NODE_KPI_PB: u32 = 127;
pub const NODE_TARGET_PREVIEW: u32 = 128;
pub const NODE_PRACTICE_CHART: u32 = 129;
pub const NODE_PRACTICE_SIDE: u32 = 130;

pub const NODE_ANA_KPI_BEST: u32 = 131;
pub const NODE_ANA_KPI_AVG: u32 = 132;
pub const NODE_ANA_KPI_ACC: u32 = 133;
pub const NODE_ANA_KPI_VOL: u32 = 134;
pub const NODE_HISTORY_LIST: u32 = 135;
pub const NODE_ANA_CHART: u32 = 136;
pub const NODE_ANA_PB_MATRIX: u32 = 137;
pub const NODE_ANA_HEATMAP: u32 = 138;

pub const NODE_DRILLS_LIST: u32 = 139;

/// Complete declarative Semantic Control v3 command surface for TypeFlow.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<practice|analytics|drills>",
        summary: "Switch active studio tab",
    },
    CommandSpec {
        verb: "category",
        args: "<prose|rust|python|custom>",
        summary: "Select typing passage category",
    },
    CommandSpec {
        verb: "duration",
        args: "<15s|30s|60s|full>",
        summary: "Select session timer duration",
    },
    CommandSpec {
        verb: "punct",
        args: "<on|off|toggle>",
        summary: "Toggle prose punctuation and casing",
    },
    CommandSpec {
        verb: "auto_indent",
        args: "<on|off|toggle>",
        summary: "Toggle code Enter auto-indent",
    },
    CommandSpec {
        verb: "passage",
        args: "<prev|next|1..N|+N|-N>",
        summary: "Select or step practice passage",
    },
    CommandSpec {
        verb: "type",
        args: "<TEXT>",
        summary: "Type characters into active practice run",
    },
    CommandSpec {
        verb: "backspace",
        args: "[word]",
        summary: "Delete last character or word",
    },
    CommandSpec {
        verb: "restart",
        args: "",
        summary: "Reset current practice session",
    },
    CommandSpec {
        verb: "finish",
        args: "",
        summary: "Finish active practice session",
    },
    CommandSpec {
        verb: "history.select",
        args: "<idx>",
        summary: "Select recent session row in Analytics",
    },
    CommandSpec {
        verb: "stats.clear",
        args: "[confirm]",
        summary: "Arm or confirm clearing saved stats",
    },
    CommandSpec {
        verb: "drill.filter",
        args: "<all|prose|rust|python|custom>",
        summary: "Filter drill library category",
    },
    CommandSpec {
        verb: "drill.scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll drill library list",
    },
    CommandSpec {
        verb: "drill.select",
        args: "<idx>",
        summary: "Load drill into editor by 0-based index",
    },
    CommandSpec {
        verb: "drill.new",
        args: "",
        summary: "Start a new blank custom drill",
    },
    CommandSpec {
        verb: "drill.title",
        args: "<TEXT>",
        summary: "Set custom drill editor title",
    },
    CommandSpec {
        verb: "drill.body",
        args: "<TEXT>",
        summary: "Set custom drill practice text",
    },
    CommandSpec {
        verb: "drill.template",
        args: "<0..2>",
        summary: "Load starter template into editor",
    },
    CommandSpec {
        verb: "drill.save",
        args: "",
        summary: "Save editor drill to custom library",
    },
    CommandSpec {
        verb: "drill.practice",
        args: "",
        summary: "Launch selected or edited drill in Practice",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Flush stats and custom drills to appdata",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full studio status summary",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
];

/// Side-effect requested by a semantic action that requires OS VFS I/O on FreeModOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SemanticEffect {
    None,
    FlushStorage,
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for TypeFlow.
pub fn schema_json(eng: &TypeFlowEngine, now_ns: u64) -> String {
    let tree = build_semantic_tree(eng, now_ns);
    app_semantic::format_schema_json("typeflow", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Builds a complete, deterministic Semantic Control v3 tree for the current TypeFlow view & state.
pub fn build_semantic_tree(eng: &TypeFlowEngine, now_ns: u64) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let phase_s = match eng.phase {
        SessionPhase::Ready => "Ready",
        SessionPhase::Running => "Running",
        SessionPhase::Finished => "Finished",
    };
    let live_wpm = if eng.phase == SessionPhase::Ready {
        eng.overall_best_wpm()
    } else {
        eng.current_wpm_x10(now_ns) / 10
    };
    let ctl_summary = format!(
        "{} | {} {} | {} | {}wpm | {} runs",
        eng.tab.label(),
        eng.category.label(),
        eng.duration.label(),
        phase_s,
        live_wpm,
        eng.history.len()
    );
    tree.app_control(layout::app_control_rect(), "TypeFlow Control", &ctl_summary);

    // 1. Global Header Navigation & Telemetry
    tree.tab(
        NODE_TAB_PRACTICE,
        layout::tab_rect(ActiveTab::Practice),
        "Practice",
        eng.tab == ActiveTab::Practice,
        false,
    );
    tree.tab(
        NODE_TAB_ANALYTICS,
        layout::tab_rect(ActiveTab::Analytics),
        "Analytics",
        eng.tab == ActiveTab::Analytics,
        false,
    );
    tree.tab(
        NODE_TAB_DRILLS,
        layout::tab_rect(ActiveTab::Drills),
        "Drills",
        eng.tab == ActiveTab::Drills,
        false,
    );

    let pb_val = format!("{} wpm", eng.overall_best_wpm());
    tree.label_val(
        NODE_HEADER_PB,
        layout::header_pb_chip_rect(),
        "Overall Personal Best",
        &pb_val,
    );

    let runs_val = format!("{} runs", eng.history.len());
    tree.label_val(
        NODE_HEADER_RUNS,
        layout::header_runs_chip_rect(),
        "Total Runs",
        &runs_val,
    );

    tree.button(
        NODE_HEADER_RESET,
        layout::header_restart_rect(),
        "Reset Session",
        true,
        false,
    );

    // 2. Active View Nodes
    match eng.tab {
        ActiveTab::Practice => build_practice_nodes(&mut tree, eng, now_ns),
        ActiveTab::Analytics => build_analytics_nodes(&mut tree, eng),
        ActiveTab::Drills => build_drills_nodes(&mut tree, eng),
    }

    // 3. Global Status Bar Readout
    tree.label_val(
        NODE_STATUS_BAR,
        layout::status_bar_rect(),
        "Status",
        &eng.status_msg,
    );

    tree
}

fn build_practice_nodes(tree: &mut SemanticTree, eng: &TypeFlowEngine, now_ns: u64) {
    // Mode bar: categories
    for (i, cat) in Category::ALL.iter().enumerate() {
        let lbl = format!("Category: {}", cat.label());
        tree.button(
            NODE_CAT_BASE + i as u32,
            layout::category_rect(i),
            &lbl,
            true,
            eng.category == *cat,
        );
    }

    // Mode bar: durations
    for (i, dur) in DurationMode::ALL.iter().enumerate() {
        let lbl = format!("Duration: {}", dur.label());
        tree.button(
            NODE_DUR_BASE + i as u32,
            layout::duration_rect(i),
            &lbl,
            true,
            eng.duration == *dur,
        );
    }

    // Punctuation / Auto-Indent toggle checkbox
    let (toggle_lbl, toggle_checked) = if eng.category.is_code() {
        ("Auto-Indent", eng.auto_indent)
    } else {
        ("Punctuation", eng.punct_enabled)
    };
    tree.checkbox(
        NODE_TOGGLE_PUNCT,
        layout::punct_toggle_rect(),
        toggle_lbl,
        toggle_checked,
        true,
    );

    // Passage navigation, adjustable slider counter & restart
    tree.button(
        NODE_PREV_SNIPPET,
        layout::prev_snippet_rect(),
        "Previous Passage",
        true,
        false,
    );
    let idx_val = format!(
        "{}/{} ({})",
        eng.current_snippet_index() + 1,
        eng.snippet_count(eng.category),
        eng.current_title
    );
    tree.slider(
        NODE_SNIPPET_COUNTER,
        layout::snippet_counter_rect(),
        "Passage Index",
        &idx_val,
        true,
        false,
    );
    tree.button(
        NODE_NEXT_SNIPPET,
        layout::next_snippet_rect(),
        "Next Passage",
        true,
        false,
    );
    tree.button(
        NODE_RESTART_BTN,
        layout::restart_btn_rect(),
        "Restart Practice",
        true,
        false,
    );

    // KPI readouts
    let wpm_x10 = eng.current_wpm_x10(now_ns);
    let raw_x10 = eng.current_raw_wpm_x10(now_ns);
    let acc_x10 = eng.accuracy_x10();
    let last_wpm = eng.history.last().map(|r| r.wpm).unwrap_or(0);

    let wpm_val = if eng.phase == SessionPhase::Ready {
        format!("{} wpm (Last run, Avg {} wpm)", last_wpm, eng.average_wpm())
    } else {
        format!(
            "{} wpm (Raw {} wpm, Con {}%)",
            wpm_x10 / 10,
            raw_x10 / 10,
            eng.consistency_pct()
        )
    };
    tree.label_val(
        NODE_KPI_WPM,
        layout::kpi_card_rect(0),
        if eng.phase == SessionPhase::Ready {
            "Last WPM"
        } else {
            "Live WPM"
        },
        &wpm_val,
    );

    let acc_val = format!(
        "{}.{}% ({} err, {}/{} ch)",
        acc_x10 / 10,
        acc_x10 % 10,
        eng.total_errors,
        eng.typed.len(),
        eng.target.len()
    );
    tree.label_val(
        NODE_KPI_ACCURACY,
        layout::kpi_card_rect(1),
        "Accuracy",
        &acc_val,
    );

    let phase_name = match eng.phase {
        SessionPhase::Ready => "Ready",
        SessionPhase::Running => "Running",
        SessionPhase::Finished => "Finished",
    };
    let timer_val = if let Some(rem) = eng.remaining_secs(now_ns) {
        format!("{}s left ({})", rem, phase_name)
    } else {
        format!(
            "{}% done, {}s elapsed ({})",
            eng.progress_permille(now_ns) / 10,
            eng.elapsed_ms(now_ns) / 1000,
            phase_name
        )
    };
    tree.label_val(
        NODE_KPI_TIMER,
        layout::kpi_card_rect(2),
        "Session Timer",
        &timer_val,
    );

    let pb_val = eng.current_pb();
    let pb_str = if pb_val > 0 {
        format!(
            "{} {}: {} wpm (Avg {}.{}% acc)",
            eng.category.label(),
            eng.duration.label(),
            pb_val,
            eng.average_acc_x10() / 10,
            eng.average_acc_x10() % 10
        )
    } else {
        format!(
            "{} {}: no PB yet (Avg {}.{}% acc)",
            eng.category.label(),
            eng.duration.label(),
            eng.average_acc_x10() / 10,
            eng.average_acc_x10() % 10
        )
    };
    tree.label_val(
        NODE_KPI_PB,
        layout::kpi_card_rect(3),
        "Mode Personal Best",
        &pb_str,
    );

    // Upcoming target excerpt so an LLM knows exactly what to type next without Vision
    let upcoming: String = eng
        .target
        .iter()
        .skip(eng.typed.len())
        .take(88)
        .map(|&c| if c == '\n' { ' ' } else { c })
        .collect();
    let preview_val = if upcoming.is_empty() {
        String::from("(passage complete)")
    } else {
        upcoming
    };
    tree.label_val(
        NODE_TARGET_PREVIEW,
        layout::typing_header_rect(),
        "Target Prompt",
        &preview_val,
    );

    // Main interactive typing document (`CAP_SET_VALUE | CAP_SCROLL | CAP_COMMAND | CAP_INVOKE`)
    let doc_label = format!("Typing Passage: {}", eng.current_title);
    let doc_value = match eng.phase {
        SessionPhase::Ready => format!("Ready ({} chars) — {}", eng.target.len(), preview_val),
        SessionPhase::Running => {
            let typed_tail: String = eng
                .typed
                .iter()
                .rev()
                .take(28)
                .copied()
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .map(|c| if c == '\n' { ' ' } else { c })
                .collect();
            format!(
                "Typed {}/{} ({} wpm): ...{}",
                eng.typed.len(),
                eng.target.len(),
                wpm_x10 / 10,
                typed_tail
            )
        }
        SessionPhase::Finished => format!(
            "Finished: {} wpm, {}.{}% acc, {} err ({}/{} ch)",
            wpm_x10 / 10,
            acc_x10 / 10,
            acc_x10 % 10,
            eng.total_errors,
            eng.correct_chars(),
            eng.target.len()
        ),
    };
    tree.push(
        NODE_TYPING_AREA,
        Role::Document,
        ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | ST_FOCUSED
            | CAP_SET_VALUE
            | CAP_SCROLL
            | CAP_COMMAND
            | CAP_INVOKE,
        layout::typing_viewport_rect(),
        &doc_label,
        &doc_value,
    );

    // WPM Curve summary panel
    let samples = if eng.phase != SessionPhase::Ready && !eng.samples.is_empty() {
        &eng.samples
    } else {
        &eng.last_samples_preview
    };
    let chart_val = if samples.is_empty() {
        String::from("No telemetry points yet")
    } else {
        let min_w = samples.iter().map(|s| s.wpm).min().unwrap_or(0);
        let max_w = samples.iter().map(|s| s.wpm).max().unwrap_or(0);
        let last_w = samples.last().map(|s| s.wpm).unwrap_or(0);
        let errs: u32 = samples.iter().map(|s| u32::from(s.errors)).sum();
        format!(
            "{} pts: {}..{} wpm (last {} wpm, {} err)",
            samples.len(),
            min_w,
            max_w,
            last_w,
            errs
        )
    };
    tree.panel(
        NODE_PRACTICE_CHART,
        layout::practice_chart_card_rect(),
        "WPM Telemetry Curve",
        &chart_val,
    );

    // Side panel: Weakest Keys or Finished Summary
    let (side_lbl, side_val) = if eng.phase == SessionPhase::Finished {
        (
            "Session Summary",
            format!(
                "Net {} / Raw {} wpm, {}.{}% acc, {}% con",
                wpm_x10 / 10,
                raw_x10 / 10,
                acc_x10 / 10,
                acc_x10 % 10,
                eng.consistency_pct()
            ),
        )
    } else {
        ("Weakest Keys", format_weakest_keys(eng))
    };
    tree.panel(
        NODE_PRACTICE_SIDE,
        layout::practice_side_content_rect(),
        side_lbl,
        &side_val,
    );

    // Bottom-right quick action buttons
    let primary_lbl = if eng.phase == SessionPhase::Finished {
        "Retry Run"
    } else {
        match eng.category {
            Category::Prose => "Try Rust",
            Category::Rust => "Try Python",
            Category::Python => "Try Custom",
            Category::Custom => "Try Prose",
        }
    };
    tree.button(
        NODE_QUICK_PRIMARY,
        layout::quick_action_primary_rect(),
        primary_lbl,
        true,
        eng.phase == SessionPhase::Finished,
    );

    let secondary_lbl = if eng.phase == SessionPhase::Finished {
        "Next Drill"
    } else {
        "Open Analytics"
    };
    tree.button(
        NODE_QUICK_SECONDARY,
        layout::quick_action_secondary_rect(),
        secondary_lbl,
        true,
        false,
    );
}

fn build_analytics_nodes(tree: &mut SemanticTree, eng: &TypeFlowEngine) {
    // 4 Analytics KPI cards
    let best_v = format!("{} wpm (all modes peak)", eng.overall_best_wpm());
    tree.label_val(
        NODE_ANA_KPI_BEST,
        layout::analytics_kpi_rect(0),
        "Overall Best",
        &best_v,
    );

    let avg_v = format!("{} wpm across {} runs", eng.average_wpm(), eng.history.len());
    tree.label_val(
        NODE_ANA_KPI_AVG,
        layout::analytics_kpi_rect(1),
        "Average WPM",
        &avg_v,
    );

    let acc_v = format!(
        "{}.{}% mean accuracy",
        eng.average_acc_x10() / 10,
        eng.average_acc_x10() % 10
    );
    tree.label_val(
        NODE_ANA_KPI_ACC,
        layout::analytics_kpi_rect(2),
        "Average Accuracy",
        &acc_v,
    );

    let vol_v = format!(
        "{} chars, {} custom drills",
        eng.total_chars_history(),
        eng.custom_drills.len()
    );
    tree.label_val(
        NODE_ANA_KPI_VOL,
        layout::analytics_kpi_rect(3),
        "Total Volume",
        &vol_v,
    );

    // Performance Trend chart summary
    let trend_val = if eng.history.is_empty() {
        String::from("No recorded runs yet")
    } else {
        let min_w = eng.history.iter().map(|r| r.wpm).min().unwrap_or(0);
        let max_w = eng.history.iter().map(|r| r.wpm).max().unwrap_or(0);
        let latest = eng.history.last().map(|r| r.wpm).unwrap_or(0);
        format!(
            "{} runs: min {} wpm, max {} wpm, latest {} wpm",
            eng.history.len(),
            min_w,
            max_w,
            latest
        )
    };
    tree.panel(
        NODE_ANA_CHART,
        layout::analytics_chart_rect(),
        "Performance Trend",
        &trend_val,
    );

    // Personal Bests Matrix summary (best across durations per category)
    let cat_best = |cat: Category| -> u32 {
        eng.personal_bests[cat.index()]
            .iter()
            .copied()
            .max()
            .unwrap_or(0)
    };
    let pb_matrix_val = format!(
        "Prose:{} Rust:{} Python:{} Custom:{} wpm",
        cat_best(Category::Prose),
        cat_best(Category::Rust),
        cat_best(Category::Python),
        cat_best(Category::Custom)
    );
    tree.panel(
        NODE_ANA_PB_MATRIX,
        layout::analytics_pb_matrix_rect(),
        "Personal Bests Matrix",
        &pb_matrix_val,
    );

    // Recent Sessions ScrollArea + hierarchical list items (non-overlapping rects!)
    let hist_hdr_val = format!("{} runs recorded", eng.history.len());
    tree.scrollarea(
        NODE_HISTORY_LIST,
        layout::analytics_runs_header_rect(),
        "Recent Sessions",
        &hist_hdr_val,
    );
    for (row, rec) in eng.history.iter().rev().take(6).enumerate() {
        let run_no = eng.history.len().saturating_sub(row);
        let lbl = format!(
            "Run #{}: {} {}",
            run_no,
            rec.category.label(),
            rec.duration.label()
        );
        let val = format!(
            "{} wpm | {}.{}% | {} err | {}% con",
            rec.wpm,
            rec.acc_x10 / 10,
            rec.acc_x10 % 10,
            rec.errors,
            rec.consistency
        );
        tree.list_item_in(
            NODE_HISTORY_ROW_BASE + row as u32,
            NODE_HISTORY_LIST,
            layout::analytics_run_row_rect(row),
            &lbl,
            &val,
            eng.selected_history_row == row,
        );
    }

    // Clear Stats button & Keyboard Heatmap summary
    let clear_lbl = if eng.confirm_clear {
        "Confirm Clear Stats"
    } else {
        "Clear Stats"
    };
    tree.button(
        NODE_CLEAR_STATS,
        layout::analytics_clear_btn_rect(),
        clear_lbl,
        true,
        eng.confirm_clear,
    );

    let hm_val = format!("Weakest: {}", format_weakest_keys(eng));
    tree.panel(
        NODE_ANA_HEATMAP,
        layout::analytics_heatmap_body_rect(),
        "Keyboard Accuracy Heatmap",
        &hm_val,
    );
}

fn build_drills_nodes(tree: &mut SemanticTree, eng: &TypeFlowEngine) {
    let drills = eng.filtered_drills();
    let total = drills.len();
    let shown_start = if total == 0 { 0 } else { eng.drill_scroll + 1 };
    let shown_end = (eng.drill_scroll + DRILL_VISIBLE_ROWS).min(total);
    let list_summary = format!("Showing {}-{} of {} drills", shown_start, shown_end, total);
    tree.scrollarea(
        NODE_DRILLS_LIST,
        layout::drills_list_header_rect(),
        "Drill Library",
        &list_summary,
    );

    // Filter pills
    let filter_names = ["All", "Prose", "Rust", "Python", "Custom"];
    for (i, &name) in filter_names.iter().enumerate() {
        let lbl = format!("Filter: {}", name);
        tree.button(
            NODE_DRILL_FILTER_BASE + i as u32,
            layout::drill_filter_rect(i),
            &lbl,
            true,
            eng.drill_filter == i,
        );
    }

    // Visible drill library items linked hierarchically to `NODE_DRILLS_LIST`
    for (vis_row, (cat, _, title, sub, chars)) in drills
        .iter()
        .skip(eng.drill_scroll)
        .take(DRILL_VISIBLE_ROWS)
        .enumerate()
    {
        let abs_row = eng.drill_scroll + vis_row;
        let lbl = format!("#{} [{}] {}", abs_row + 1, cat.badge(), title);
        let val = format!("{} ({} ch)", sub, chars);
        tree.list_item_in(
            NODE_DRILL_ROW_BASE + vis_row as u32,
            NODE_DRILLS_LIST,
            layout::drill_row_rect(vis_row),
            &lbl,
            &val,
            eng.selected_drill_row == abs_row,
        );
    }

    // Editor inputs
    tree.textbox(
        NODE_EDITOR_TITLE,
        layout::editor_title_rect(),
        "Drill Title",
        &eng.editor_title,
        eng.editor_focus == EditorFocus::Title,
    );
    tree.textbox(
        NODE_EDITOR_BODY,
        layout::editor_body_rect(),
        "Drill Practice Text",
        &eng.editor_body,
        eng.editor_focus == EditorFocus::Body,
    );

    // Quick templates
    for (i, &(name, _)) in QUICK_TEMPLATES.iter().enumerate() {
        let lbl = format!("Template: {}", name);
        tree.button(
            NODE_TEMPLATE_BASE + i as u32,
            layout::quick_template_rect(i),
            &lbl,
            true,
            false,
        );
    }

    // Main editor actions
    tree.button(
        NODE_SAVE_CUSTOM,
        layout::save_custom_btn_rect(),
        "Save Custom Drill",
        true,
        false,
    );
    tree.button(
        NODE_PRACTICE_DRILL,
        layout::practice_drill_btn_rect(),
        "Practice Selected Drill",
        true,
        false,
    );
    tree.button(
        NODE_NEW_CUSTOM,
        layout::new_custom_btn_rect(),
        "New Blank Drill",
        true,
        false,
    );
}

fn format_weakest_keys(eng: &TypeFlowEngine) -> String {
    let weak = eng.weakest_keys(4);
    if weak.is_empty() {
        return String::from("No key stats yet");
    }
    let mut out = String::new();
    for (i, ks) in weak.iter().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(&format!("{}:{}%", ks.ch.to_ascii_uppercase(), ks.acc_x10 / 10));
    }
    out
}

fn unquote_if_wrapped(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2 {
        let bytes = t.as_bytes();
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &t[1..t.len() - 1];
        }
    }
    t
}

fn parse_category(arg: &str) -> Option<Category> {
    let s = arg.trim();
    if verb_eq(s, "prose") || s == "0" {
        Some(Category::Prose)
    } else if verb_eq(s, "rust") || s == "1" {
        Some(Category::Rust)
    } else if verb_eq(s, "python") || verb_eq(s, "py") || s == "2" {
        Some(Category::Python)
    } else if verb_eq(s, "custom") || s == "3" {
        Some(Category::Custom)
    } else {
        None
    }
}

fn parse_duration(arg: &str) -> Option<DurationMode> {
    let s = arg.trim();
    if verb_eq(s, "15s") || s == "15" || s == "0" {
        Some(DurationMode::Sec15)
    } else if verb_eq(s, "30s") || s == "30" || s == "1" {
        Some(DurationMode::Sec30)
    } else if verb_eq(s, "60s") || s == "60" || s == "2" {
        Some(DurationMode::Sec60)
    } else if verb_eq(s, "full") || s == "3" {
        Some(DurationMode::Full)
    } else {
        None
    }
}

fn handle_passage_adjust(eng: &mut TypeFlowEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if verb_eq(s, "next") {
        eng.next_snippet();
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "prev") || verb_eq(s, "previous") {
        eng.prev_snippet();
        return SemanticOutcome::Ok;
    }
    let count = eng.snippet_count(eng.category);
    if count == 0 {
        return SemanticOutcome::Unsupported;
    }
    let cur_1based = (eng.current_snippet_index() + 1) as i32;
    let Some(target) = parse_adjust_delta(s, cur_1based, 1, 1, count as i32) else {
        return SemanticOutcome::Unsupported;
    };
    if eng.select_snippet((target - 1) as usize) {
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

fn handle_drill_scroll(eng: &mut TypeFlowEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let total = eng.filtered_drills().len();
    let max_scroll = total.saturating_sub(DRILL_VISIBLE_ROWS);
    if verb_eq(s, "up") {
        eng.drill_scroll = eng.drill_scroll.saturating_sub(1);
    } else if verb_eq(s, "down") {
        eng.drill_scroll = (eng.drill_scroll + 1).min(max_scroll);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        eng.drill_scroll = eng.drill_scroll.saturating_sub(DRILL_VISIBLE_ROWS);
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        eng.drill_scroll = (eng.drill_scroll + DRILL_VISIBLE_ROWS).min(max_scroll);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        eng.drill_scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        eng.drill_scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, eng.drill_scroll as i32, 2, 0, max_scroll as i32) {
        eng.drill_scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    eng.status_msg = format!("Drill list scroll {}/{}", eng.drill_scroll, max_scroll);
    SemanticOutcome::Ok
}

fn handle_history_scroll(eng: &mut TypeFlowEngine, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let count = eng.history.len().min(6);
    if count == 0 {
        eng.status_msg = String::from("No recent runs to scroll");
        return SemanticOutcome::Ok;
    }
    let max_row = count - 1;
    let next = if verb_eq(s, "up") {
        eng.selected_history_row.saturating_sub(1)
    } else if verb_eq(s, "down") {
        (eng.selected_history_row + 1).min(max_row)
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        0
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        max_row
    } else if let Some(v) =
        parse_adjust_delta(s, eng.selected_history_row as i32, 1, 0, max_row as i32)
    {
        v.max(0) as usize
    } else {
        return SemanticOutcome::Unsupported;
    };
    eng.select_history_row(next);
    SemanticOutcome::Ok
}

/// Execute a Semantic Control v3 command string against TypeFlow engine state.
pub fn execute_command(
    eng: &mut TypeFlowEngine,
    raw: &str,
    now_ns: u64,
) -> (SemanticOutcome, SemanticEffect) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "tab") {
        let a = args.trim();
        let tab = if verb_eq(a, "practice") || a == "0" {
            ActiveTab::Practice
        } else if verb_eq(a, "analytics") || a == "1" {
            ActiveTab::Analytics
        } else if verb_eq(a, "drills") || a == "2" {
            ActiveTab::Drills
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.handle_hit(Hit::Tab(tab));
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "category") || verb_eq(verb, "cat") {
        let Some(cat) = parse_category(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_category(cat);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "duration") || verb_eq(verb, "dur") {
        let Some(dur) = parse_duration(args) else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.set_duration(dur);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "punct") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_punct();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !eng.punct_enabled {
                eng.toggle_punct();
            }
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if eng.punct_enabled {
                eng.toggle_punct();
            }
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "auto_indent") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            eng.toggle_auto_indent();
        } else if verb_eq(a, "on") || a == "1" || verb_eq(a, "true") {
            if !eng.auto_indent {
                eng.toggle_auto_indent();
            }
        } else if verb_eq(a, "off") || a == "0" || verb_eq(a, "false") {
            if eng.auto_indent {
                eng.toggle_auto_indent();
            }
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "passage") || verb_eq(verb, "snippet") {
        return (handle_passage_adjust(eng, args), SemanticEffect::None);
    }

    if verb_eq(verb, "type") {
        let text = unquote_if_wrapped(args);
        if text.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        if eng.tab != ActiveTab::Practice {
            eng.handle_hit(Hit::Tab(ActiveTab::Practice));
        }
        eng.type_text_semantic(text, now_ns);
        let eff = if eng.dirty_stats {
            SemanticEffect::FlushStorage
        } else {
            SemanticEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "backspace") {
        let delete_word = verb_eq(args.trim(), "word");
        if !args.trim().is_empty() && !delete_word {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        let _ = eng.backspace(delete_word);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "restart") || verb_eq(verb, "reset") {
        eng.tab = ActiveTab::Practice;
        eng.reset_session();
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "finish") {
        if eng.phase == SessionPhase::Running {
            let t = now_ns.max(eng.last_tick_ns.saturating_add(500_000_000));
            eng.finish_session(t);
            return (SemanticOutcome::Ok, SemanticEffect::FlushStorage);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "history.select") {
        let Ok(row) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if row >= eng.history.len().min(6) {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.select_history_row(row);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "stats.clear") {
        let a = args.trim();
        if verb_eq(a, "confirm") || verb_eq(a, "force") {
            eng.clear_stats_now();
            return (SemanticOutcome::Ok, SemanticEffect::FlushStorage);
        }
        if a.is_empty() {
            eng.handle_hit(Hit::ClearHistoryBtn);
            let eff = if eng.dirty_stats {
                SemanticEffect::FlushStorage
            } else {
                SemanticEffect::None
            };
            return (SemanticOutcome::Ok, eff);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.filter") {
        let a = args.trim();
        let idx = if verb_eq(a, "all") || a == "0" {
            0
        } else if verb_eq(a, "prose") || a == "1" {
            1
        } else if verb_eq(a, "rust") || a == "2" {
            2
        } else if verb_eq(a, "python") || verb_eq(a, "py") || a == "3" {
            3
        } else if verb_eq(a, "custom") || a == "4" {
            4
        } else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        eng.handle_hit(Hit::DrillFilter(idx));
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.scroll") {
        return (handle_drill_scroll(eng, args), SemanticEffect::None);
    }

    if verb_eq(verb, "drill.select") {
        let Ok(abs_row) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if abs_row >= eng.filtered_drills().len() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.load_drill_into_editor(abs_row);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.new") {
        eng.handle_hit(Hit::NewCustomBtn);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.title") {
        let title = unquote_if_wrapped(args);
        if title.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.set_editor_title(title);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.body") {
        let body = unquote_if_wrapped(args);
        if body.is_empty() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.set_editor_body(body);
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.template") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        };
        if idx >= QUICK_TEMPLATES.len() {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        eng.handle_hit(Hit::QuickTemplate(idx));
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.save") {
        if eng.save_custom_drill() {
            return (SemanticOutcome::Ok, SemanticEffect::FlushStorage);
        }
        return (SemanticOutcome::Unsupported, SemanticEffect::None);
    }

    if verb_eq(verb, "drill.practice") {
        eng.handle_hit(Hit::PracticeDrillBtn);
        let eff = if eng.dirty_drills {
            SemanticEffect::FlushStorage
        } else {
            SemanticEffect::None
        };
        return (SemanticOutcome::Ok, eff);
    }

    if verb_eq(verb, "save") {
        eng.dirty_stats = true;
        eng.dirty_drills = true;
        eng.status_msg = format!(
            "Saved {} runs & {} custom drills",
            eng.history.len(),
            eng.custom_drills.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::FlushStorage);
    }

    if verb_eq(verb, "help") {
        eng.status_msg = String::from(
            "Cmds: tab category duration punct auto_indent passage type backspace restart finish drill.* stats.clear save status",
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(eng, now_ns);
        eng.status_msg = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    if verb_eq(verb, "status") {
        let wpm = eng.current_wpm_x10(now_ns) / 10;
        let acc = eng.accuracy_x10();
        eng.status_msg = format!(
            "{} | {} {} '{}' | {} wpm ({}.{}% acc) | PB {} | {} runs",
            eng.tab.label(),
            eng.category.label(),
            eng.duration.label(),
            eng.current_title,
            wpm,
            acc / 10,
            acc % 10,
            eng.overall_best_wpm(),
            eng.history.len()
        );
        return (SemanticOutcome::Ok, SemanticEffect::None);
    }

    (SemanticOutcome::Unsupported, SemanticEffect::None)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` against TypeFlow engine state and report any OS storage side-effect.
pub fn handle_semantic_act_with_effect(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ns: u64,
) -> (SemanticOutcome, SemanticEffect) {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(eng, cmd, now_ns)
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }

    // 1. Global Header Tabs & Reset (available on all tabs)
    match node_id {
        NODE_TAB_PRACTICE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.handle_hit(Hit::Tab(ActiveTab::Practice));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_TAB_ANALYTICS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.handle_hit(Hit::Tab(ActiveTab::Analytics));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_TAB_DRILLS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.handle_hit(Hit::Tab(ActiveTab::Drills));
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_HEADER_RESET => {
            return match action {
                SemanticAction::Invoke => {
                    eng.handle_hit(Hit::HeaderRestart);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_TOGGLE_PUNCT => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    eng.handle_hit(Hit::TogglePunct);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                }
                _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
            };
        }
        NODE_HEADER_PB | NODE_HEADER_RUNS | NODE_STATUS_BAR => {
            return (SemanticOutcome::Unsupported, SemanticEffect::None);
        }
        _ => {}
    }

    // 2. View-Specific Nodes (nodes from inactive views return NotFound)
    match eng.tab {
        ActiveTab::Practice => handle_practice_act(eng, node_id, action, now_ns),
        ActiveTab::Analytics => handle_analytics_act(eng, node_id, action),
        ActiveTab::Drills => handle_drills_act(eng, node_id, action),
    }
}

/// Pure host-testable semantic action handler.
#[allow(dead_code)]
pub fn handle_semantic_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ns: u64,
) -> SemanticOutcome {
    handle_semantic_act_with_effect(eng, node_id, action, now_ns).0
}

fn handle_practice_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ns: u64,
) -> (SemanticOutcome, SemanticEffect) {
    if (NODE_CAT_BASE..NODE_CAT_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_CAT_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.handle_hit(Hit::Category(idx));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    if (NODE_DUR_BASE..NODE_DUR_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_DUR_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.handle_hit(Hit::Duration(idx));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => {
                let cur = eng.duration.index() as i32;
                let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 3) else {
                    return (SemanticOutcome::Unsupported, SemanticEffect::None);
                };
                if let Some(d) = DurationMode::from_index(next as usize) {
                    eng.set_duration(d);
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (SemanticOutcome::Unsupported, SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    match node_id {
        NODE_PREV_SNIPPET => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::PrevSnippet);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_passage_adjust(eng, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_SNIPPET_COUNTER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                (handle_passage_adjust(eng, arg), SemanticEffect::None)
            }
            SemanticAction::Invoke => {
                eng.next_snippet();
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_NEXT_SNIPPET => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::NextSnippet);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::Adjust(arg) => (handle_passage_adjust(eng, arg), SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_RESTART_BTN => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::RestartBtn);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_QUICK_PRIMARY => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::QuickActionPrimary);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_QUICK_SECONDARY => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::QuickActionSecondary);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_TYPING_AREA => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.handle_hit(Hit::TypingArea);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(text) => {
                eng.type_text_semantic(text, now_ns);
                let eff = if eng.dirty_stats {
                    SemanticEffect::FlushStorage
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            SemanticAction::Command(cmd) => execute_command(eng, cmd, now_ns),
            SemanticAction::Scroll(arg) => {
                let s = arg.trim();
                if verb_eq(s, "down") || verb_eq(s, "next") || verb_eq(s, "page_down") {
                    eng.next_snippet();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else if verb_eq(s, "up") || verb_eq(s, "prev") || verb_eq(s, "page_up") {
                    eng.prev_snippet();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "reset") {
                    eng.reset_session();
                    (SemanticOutcome::Ok, SemanticEffect::None)
                } else {
                    (handle_passage_adjust(eng, s), SemanticEffect::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_KPI_WPM
        | NODE_KPI_ACCURACY
        | NODE_KPI_TIMER
        | NODE_KPI_PB
        | NODE_TARGET_PREVIEW
        | NODE_PRACTICE_CHART
        | NODE_PRACTICE_SIDE => (SemanticOutcome::Unsupported, SemanticEffect::None),
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

fn handle_analytics_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    if (NODE_HISTORY_ROW_BASE..NODE_HISTORY_ROW_BASE + 6).contains(&node_id) {
        if let SemanticAction::Scroll(arg) = action {
            return (handle_history_scroll(eng, arg), SemanticEffect::None);
        }
        let row = (node_id - NODE_HISTORY_ROW_BASE) as usize;
        if row >= eng.history.len().min(6) {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                eng.handle_hit(Hit::HistoryRow(row));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    match node_id {
        NODE_HISTORY_LIST => match action {
            SemanticAction::Scroll(arg) => (handle_history_scroll(eng, arg), SemanticEffect::None),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_CLEAR_STATS => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::ClearHistoryBtn);
                let eff = if eng.dirty_stats {
                    SemanticEffect::FlushStorage
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_ANA_KPI_BEST
        | NODE_ANA_KPI_AVG
        | NODE_ANA_KPI_ACC
        | NODE_ANA_KPI_VOL
        | NODE_ANA_CHART
        | NODE_ANA_PB_MATRIX
        | NODE_ANA_HEATMAP => (SemanticOutcome::Unsupported, SemanticEffect::None),
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

fn handle_drills_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, SemanticEffect) {
    if (NODE_DRILL_FILTER_BASE..NODE_DRILL_FILTER_BASE + 5).contains(&node_id) {
        let idx = (node_id - NODE_DRILL_FILTER_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.handle_hit(Hit::DrillFilter(idx));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    if (NODE_TEMPLATE_BASE..NODE_TEMPLATE_BASE + 3).contains(&node_id) {
        let idx = (node_id - NODE_TEMPLATE_BASE) as usize;
        return match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::QuickTemplate(idx));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    if (NODE_DRILL_ROW_BASE..NODE_DRILL_ROW_BASE + DRILL_VISIBLE_ROWS as u32).contains(&node_id) {
        if let SemanticAction::Scroll(arg) = action {
            return (handle_drill_scroll(eng, arg), SemanticEffect::None);
        }
        let vis_row = (node_id - NODE_DRILL_ROW_BASE) as usize;
        let abs_row = eng.drill_scroll.saturating_add(vis_row);
        if abs_row >= eng.filtered_drills().len() {
            return (SemanticOutcome::NotFound, SemanticEffect::None);
        }
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                eng.handle_hit(Hit::DrillRow(vis_row));
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        };
    }
    match node_id {
        NODE_DRILLS_LIST => match action {
            SemanticAction::Scroll(arg) => (handle_drill_scroll(eng, arg), SemanticEffect::None),
            SemanticAction::Focus => (SemanticOutcome::Ok, SemanticEffect::None),
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_EDITOR_TITLE => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.handle_hit(Hit::EditorTitle);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(text) => {
                eng.set_editor_title(text);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_EDITOR_BODY => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.handle_hit(Hit::EditorBody);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            SemanticAction::SetValue(text) => {
                eng.set_editor_body(text);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_SAVE_CUSTOM => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::SaveCustomBtn);
                let eff = if eng.dirty_drills {
                    SemanticEffect::FlushStorage
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_PRACTICE_DRILL => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::PracticeDrillBtn);
                let eff = if eng.dirty_drills {
                    SemanticEffect::FlushStorage
                } else {
                    SemanticEffect::None
                };
                (SemanticOutcome::Ok, eff)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        NODE_NEW_CUSTOM => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::NewCustomBtn);
                (SemanticOutcome::Ok, SemanticEffect::None)
            }
            _ => (SemanticOutcome::Unsupported, SemanticEffect::None),
        },
        _ => (SemanticOutcome::NotFound, SemanticEffect::None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SemanticLogger,
        CAP_ADJUST, SCHEMA_JSON_MAX, ST_CHECKED, ST_SELECTED,
    };
    use crate::layout::{WIN_H, WIN_W};

    fn validate_json(s: &str) -> Result<(), String> {
        struct Parser<'a> {
            b: &'a [u8],
            i: usize,
        }
        impl<'a> Parser<'a> {
            fn ws(&mut self) {
                while self.i < self.b.len()
                    && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t')
                {
                    self.i += 1;
                }
            }
            fn peek(&self) -> Option<u8> {
                self.b.get(self.i).copied()
            }
            fn value(&mut self) -> Result<(), String> {
                self.ws();
                match self.peek() {
                    Some(b'{') => self.object(),
                    Some(b'[') => self.array(),
                    Some(b'"') => self.string(),
                    Some(b'0'..=b'9' | b'-') => self.number(),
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
            fn object(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    self.string()?;
                    self.ws();
                    if self.peek() != Some(b':') {
                        return Err(format!("expected ':' at {}", self.i));
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn array(&mut self) -> Result<(), String> {
                self.i += 1;
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(());
                        }
                        other => {
                            return Err(format!("expected ',' or ']' at {}: {:?}", self.i, other))
                        }
                    }
                }
            }
            fn string(&mut self) -> Result<(), String> {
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
                            self.i += 1;
                            match self.peek() {
                                Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => {
                                    self.i += 1;
                                }
                                Some(b'u') => {
                                    self.i += 1;
                                    if self.i + 4 > self.b.len()
                                        || !self.b[self.i..self.i + 4]
                                            .iter()
                                            .all(|c| c.is_ascii_hexdigit())
                                    {
                                        return Err(format!("bad \\u escape at {}", self.i));
                                    }
                                    self.i += 4;
                                }
                                other => {
                                    return Err(format!("bad escape {:?} at {}", other, self.i))
                                }
                            }
                        }
                        c if c < 0x20 => {
                            return Err(format!("unescaped control byte {} at {}", c, self.i))
                        }
                        _ => self.i += 1,
                    }
                }
                Err(String::from("unterminated string"))
            }
            fn number(&mut self) -> Result<(), String> {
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
        let mut p = Parser {
            b: s.as_bytes(),
            i: 0,
        };
        p.value()?;
        p.ws();
        if p.i != p.b.len() {
            return Err(format!("trailing bytes at {}", p.i));
        }
        Ok(())
    }

    fn assert_unique_and_non_overlapping_interactive(tree: &SemanticTree) {
        let mut seen: Vec<&str> = Vec::new();
        let interactive: Vec<_> = tree
            .nodes()
            .iter()
            .filter(|n| (n.states & ST_INTERACTIVE) != 0)
            .collect();
        for n in &interactive {
            assert!(
                !seen.contains(&n.label.as_str()),
                "duplicate interactive label '{}' (id={})",
                n.label,
                n.id
            );
            seen.push(&n.label);
        }
        for i in 0..interactive.len() {
            for j in (i + 1)..interactive.len() {
                assert!(
                    interactive[i].rect.intersect(interactive[j].rect).is_empty(),
                    "overlapping interactive rects: {} ('{}') {:?} vs {} ('{}') {:?}",
                    interactive[i].id,
                    interactive[i].label,
                    interactive[i].rect,
                    interactive[j].id,
                    interactive[j].label,
                    interactive[j].rect
                );
            }
        }
    }

    #[test]
    fn semantic_tree_valid_v3_across_all_views_and_states() {
        let mut eng = TypeFlowEngine::new();
        let t0 = 1_000_000_000u64;

        // 1. Practice Ready (default)
        let tree_ready = build_semantic_tree(&eng, t0);
        tree_ready.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_and_non_overlapping_interactive(&tree_ready);
        assert!(tree_ready.len() >= 26);
        assert_eq!(tree_ready.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(
            tree_ready.find(NODE_SNIPPET_COUNTER).unwrap().role,
            Role::Slider
        );
        assert_ne!(
            tree_ready.find(NODE_SNIPPET_COUNTER).unwrap().states & CAP_ADJUST,
            0
        );
        assert_eq!(
            tree_ready.find(NODE_TAB_PRACTICE).unwrap().states & ST_SELECTED,
            ST_SELECTED
        );
        assert!(tree_ready
            .find(NODE_TARGET_PREVIEW)
            .unwrap()
            .value
            .starts_with("the quiet rhythm"));

        // 2. Practice Running (via semantic SetValue on TypingArea)
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_TYPING_AREA,
                SemanticAction::SetValue("the quiet"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.phase, SessionPhase::Running);
        let tree_running = build_semantic_tree(&eng, t0 + 2_000_000_000);
        tree_running.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_and_non_overlapping_interactive(&tree_running);
        assert!(tree_running.find(NODE_KPI_WPM).unwrap().value.contains("wpm"));
        assert!(tree_running
            .find(NODE_TYPING_AREA)
            .unwrap()
            .value
            .contains("Typed 9/"));

        // 3. Practice Rust Code mode + Finished state
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CAT_BASE + 1, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.category, Category::Rust);
        eng.target = "fn ok() -> u32 { 1 }".chars().collect();
        eng.reset_session();
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_TYPING_AREA,
                SemanticAction::SetValue("fn ok() -> u32 { 1 }"),
                t0 + 5_000_000_000,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.phase, SessionPhase::Finished);
        let tree_finished = build_semantic_tree(&eng, t0 + 8_000_000_000);
        tree_finished.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_and_non_overlapping_interactive(&tree_finished);
        assert_eq!(
            tree_finished.find(NODE_QUICK_PRIMARY).unwrap().label,
            "Retry Run"
        );
        assert!(tree_finished
            .find(NODE_PRACTICE_SIDE)
            .unwrap()
            .value
            .contains("Net"));

        // 4. Analytics view (default + armed clear + empty history)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_ANALYTICS, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        let tree_ana = build_semantic_tree(&eng, t0);
        tree_ana.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_and_non_overlapping_interactive(&tree_ana);
        assert_eq!(
            tree_ana.find(NODE_HISTORY_LIST).unwrap().role,
            Role::ScrollArea
        );
        assert_eq!(
            tree_ana.find(NODE_HISTORY_ROW_BASE).unwrap().parent_id,
            NODE_HISTORY_LIST
        );
        assert!(tree_ana
            .find(NODE_ANA_PB_MATRIX)
            .unwrap()
            .value
            .contains("Prose:"));

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CLEAR_STATS, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.confirm_clear);
        let tree_ana_confirm = build_semantic_tree(&eng, t0);
        tree_ana_confirm.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(
            tree_ana_confirm.find(NODE_CLEAR_STATS).unwrap().label,
            "Confirm Clear Stats"
        );

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CLEAR_STATS, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.history.is_empty());
        let tree_ana_empty = build_semantic_tree(&eng, t0);
        tree_ana_empty.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(tree_ana_empty.find(NODE_HISTORY_ROW_BASE).is_none());

        // 5. Drills view (default + scrolled + focused editor)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_DRILLS, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        eng.scroll_drills(4);
        eng.editor_focus = EditorFocus::Body;
        let tree_drills = build_semantic_tree(&eng, t0);
        tree_drills.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_unique_and_non_overlapping_interactive(&tree_drills);
        assert_eq!(
            tree_drills.find(NODE_DRILLS_LIST).unwrap().role,
            Role::ScrollArea
        );
        assert_eq!(
            tree_drills.find(NODE_DRILL_ROW_BASE).unwrap().parent_id,
            NODE_DRILLS_LIST
        );
        assert_ne!(
            tree_drills.find(NODE_EDITOR_BODY).unwrap().states & ST_FOCUSED,
            0
        );
        assert!(tree_drills
            .find(NODE_DRILLS_LIST)
            .unwrap()
            .value
            .contains("Showing 5-"));
    }

    #[test]
    fn semantic_act_all_eight_variants_and_notfound() {
        let mut eng = TypeFlowEngine::new();
        let t0 = 2_000_000_000u64;

        // Toggle Punctuation checkbox in Prose mode
        assert!(!eng.punct_enabled);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TOGGLE_PUNCT, SemanticAction::Toggle, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.punct_enabled);
        let tree = build_semantic_tree(&eng, t0);
        assert_ne!(tree.find(NODE_TOGGLE_PUNCT).unwrap().states & ST_CHECKED, 0);

        // Adjust on Passage Selector slider & Duration mode
        assert_eq!(eng.current_snippet_index(), 0);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_SNIPPET_COUNTER,
                SemanticAction::Adjust("+2"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 2);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_SNIPPET_COUNTER,
                SemanticAction::Adjust("dec"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 1);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_DUR_BASE, SemanticAction::Adjust("inc"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.duration, DurationMode::Sec60);

        // Scroll on Typing Area
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TYPING_AREA, SemanticAction::Scroll("next"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 2);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TYPING_AREA, SemanticAction::Scroll("prev"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 1);

        // Select Rust category and Toggle Auto-Indent checkbox
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CAT_BASE + 1, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.auto_indent);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TOGGLE_PUNCT, SemanticAction::Toggle, t0),
            SemanticOutcome::Ok
        );
        assert!(!eng.auto_indent);

        // Invoke Next Passage
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_NEXT_SNIPPET, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 1);

        // Inactive-tab node returns NotFound; read-only active node returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CLEAR_STATS, SemanticAction::Invoke, t0),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_STATUS_BAR, SemanticAction::Invoke, t0),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(&mut eng, 999_999, SemanticAction::Invoke, t0),
            SemanticOutcome::NotFound
        );

        // Scroll on Analytics History List
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_ANALYTICS, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_HISTORY_LIST,
                SemanticAction::Scroll("down"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_history_row, 1);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_HISTORY_LIST,
                SemanticAction::Scroll("top"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_history_row, 0);

        // Switch to Drills, Scroll Drill Library, Focus + SetValue on editor fields, Save & Practice
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_DRILLS, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_DRILLS_LIST,
                SemanticAction::Scroll("bottom"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert!(eng.drill_scroll > 0);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_DRILLS_LIST, SemanticAction::Scroll("top"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.drill_scroll, 0);

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_EDITOR_TITLE, SemanticAction::Focus, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.editor_focus, EditorFocus::Title);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_EDITOR_TITLE,
                SemanticAction::SetValue("Semantic Sprint"),
                t0,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.editor_title, "Semantic Sprint");
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NODE_EDITOR_BODY,
                SemanticAction::SetValue("semantic actions make native os apps easy to automate"),
                t0,
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_SAVE_CUSTOM, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.dirty_drills);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_PRACTICE_DRILL, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.tab, ActiveTab::Practice);
        assert_eq!(eng.category, Category::Custom);
        assert_eq!(eng.current_title, "Semantic Sprint");
    }

    #[test]
    fn v3_commands_cover_full_typeflow_workflow_and_reject_malformed() {
        let mut eng = TypeFlowEngine::new();
        let t0 = 5_000_000_000u64;

        // Category, duration, punct, auto_indent, passage
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("category rust"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.category, Category::Rust);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("duration full"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.duration, DurationMode::Full);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("auto_indent off"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert!(!eng.auto_indent);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("punct on"), t0),
            SemanticOutcome::Ok
        );
        assert!(eng.punct_enabled);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("passage 3"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 2);

        // Type, backspace, finish, restart via Command & SetValue fallback
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::SetValue("type \"impl<T\""),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.phase, SessionPhase::Running);
        assert_eq!(eng.typed.len(), 6);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("backspace"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.typed.len(), 5);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("finish"),
                t0 + 2_000_000_000
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.phase, SessionPhase::Finished);
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("restart"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.phase, SessionPhase::Ready);

        // Analytics tab, history.select, stats.clear confirm
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("tab analytics"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.tab, ActiveTab::Analytics);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("history.select 1"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.selected_history_row, 1);
        let (out_clr, eff_clr) = handle_semantic_act_with_effect(
            &mut eng,
            NID_APP_CTL,
            SemanticAction::Command("stats.clear confirm"),
            t0,
        );
        assert_eq!((out_clr, eff_clr), (SemanticOutcome::Ok, SemanticEffect::FlushStorage));
        assert!(eng.history.is_empty());

        // Drills workflow via NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("tab drills"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.filter rust"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.drill_filter, 2);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.filter all"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.scroll down"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.drill_scroll, 1);
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.select 2"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.template 1"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.new"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.title \"Zero Float Drill\""),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.body \"clean deterministic typing control v3\""),
                t0
            ),
            SemanticOutcome::Ok
        );
        let (out_dsave, eff_dsave) = handle_semantic_act_with_effect(
            &mut eng,
            NID_APP_CTL,
            SemanticAction::Command("drill.save"),
            t0,
        );
        assert_eq!(
            (out_dsave, eff_dsave),
            (SemanticOutcome::Ok, SemanticEffect::FlushStorage)
        );
        assert_eq!(
            handle_semantic_act(
                &mut eng,
                NID_APP_CTL,
                SemanticAction::Command("drill.practice"),
                t0
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.tab, ActiveTab::Practice);
        assert_eq!(eng.current_title, "Zero Float Drill");

        // Save, help, schema, status
        let (out_save, eff_save) = handle_semantic_act_with_effect(
            &mut eng,
            NID_APP_CTL,
            SemanticAction::Command("save"),
            t0,
        );
        assert_eq!(
            (out_save, eff_save),
            (SemanticOutcome::Ok, SemanticEffect::FlushStorage)
        );
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("help"), t0),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Cmds:"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("schema"), t0),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command("status"), t0),
            SemanticOutcome::Ok
        );
        assert!(eng.status_msg.contains("Zero Float Drill"));

        // Malformed commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_cmd",
            "tab bogus",
            "category cobol",
            "duration 999s",
            "punct maybe",
            "auto_indent maybe",
            "passage bogus",
            "type",
            "backspace sideways",
            "finish",
            "history.select 99",
            "stats.clear bogus",
            "drill.filter bogus",
            "drill.scroll sideways",
            "drill.select 999",
            "drill.template 99",
        ] {
            assert_eq!(
                handle_semantic_act(&mut eng, NID_APP_CTL, SemanticAction::Command(bad), t0),
                SemanticOutcome::Unsupported,
                "expected Unsupported for command {:?}",
                bad
            );
        }

        build_semantic_tree(&eng, t0).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut eng = TypeFlowEngine::new();
        let t0 = 1_000_000_000u64;
        let tree = build_semantic_tree(&eng, t0);

        let mut logger = core::mem::replace(&mut eng.sem_log, SemanticLogger::new("typeflow"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("category python")),
            &mut logger,
            1000,
            Some(&tree),
            |nid, act| handle_semantic_act(&mut eng, nid, act, t0),
        );
        eng.sem_log = logger;

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(eng.category, Category::Python);
        assert_eq!(eng.sem_log.last().unwrap().kind, LogKind::Cmd);
        assert_eq!(eng.sem_log.last().unwrap().verb, "command");
        assert_eq!(eng.sem_log.last().unwrap().target, "TypeFlow Control");

        assert_logger_bounded_and_redacted(&mut eng.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let eng = TypeFlowEngine::new();
        let json = schema_json(&eng, 0);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("schema_json must produce strictly valid JSON");
        assert!(json.contains("\"app_id\":\"typeflow\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
                cmd.verb
            );
        }

        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&TypeFlowEngine::new(), 0)"
        );
    }
}
