//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` handler for TypeFlow.
//!
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Every node uses the exact window-local `Rect`s painted by `ui.rs` via `layout.rs`.

use alloc::format;
use alloc::string::String;

use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::drills::{Category, DurationMode, QUICK_TEMPLATES};
use crate::engine::{EditorFocus, SessionPhase, TypeFlowEngine};
use crate::layout::{self, ActiveTab, Hit, DRILL_VISIBLE_ROWS};

// ── Stable Semantic Node IDs ───────────────────────────────────────────────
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

// 120..139: Live telemetry, outputs, previews & status readouts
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

/// Builds a complete, deterministic semantic tree for the current TypeFlow view & state.
pub fn build_semantic_tree(eng: &TypeFlowEngine, now_ns: u64) -> SemanticTree {
    let mut tree = SemanticTree::new();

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

    // Passage navigation & restart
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
    tree.label_val(
        NODE_SNIPPET_COUNTER,
        layout::snippet_counter_rect(),
        "Passage Index",
        &idx_val,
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

    // Main interactive typing document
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
                .collect::<alloc::vec::Vec<_>>()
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
    tree.document(
        NODE_TYPING_AREA,
        layout::typing_viewport_rect(),
        &doc_label,
        &doc_value,
        true,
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

    // Recent Sessions list header + visible rows
    let hist_hdr_val = format!("{} runs recorded", eng.history.len());
    tree.list(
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
        tree.list_item(
            NODE_HISTORY_ROW_BASE + row as u32,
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
    tree.list(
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

    // Visible drill library items
    for (vis_row, (cat, _, title, sub, chars)) in drills
        .iter()
        .skip(eng.drill_scroll)
        .take(DRILL_VISIBLE_ROWS)
        .enumerate()
    {
        let abs_row = eng.drill_scroll + vis_row;
        let lbl = format!("#{} [{}] {}", abs_row + 1, cat.badge(), title);
        let val = format!("{} ({} ch)", sub, chars);
        tree.list_item(
            NODE_DRILL_ROW_BASE + vis_row as u32,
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

/// Handles a direct zero-coordinate `OP_SEMANTIC_ACT` request against TypeFlow's engine state.
pub fn handle_semantic_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ns: u64,
) -> SemanticOutcome {
    // 1. Global Header Tabs & Reset (available on all tabs)
    match node_id {
        NODE_TAB_PRACTICE => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.handle_hit(Hit::Tab(ActiveTab::Practice));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_TAB_ANALYTICS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.handle_hit(Hit::Tab(ActiveTab::Analytics));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_TAB_DRILLS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    eng.handle_hit(Hit::Tab(ActiveTab::Drills));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_HEADER_RESET => {
            return match action {
                SemanticAction::Invoke => {
                    eng.handle_hit(Hit::HeaderRestart);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_TOGGLE_PUNCT => {
            return match action {
                SemanticAction::Toggle | SemanticAction::Invoke => {
                    eng.handle_hit(Hit::TogglePunct);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            };
        }
        NODE_HEADER_PB | NODE_HEADER_RUNS | NODE_STATUS_BAR => {
            return SemanticOutcome::Unsupported;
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

fn handle_practice_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
    now_ns: u64,
) -> SemanticOutcome {
    if (NODE_CAT_BASE..NODE_CAT_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_CAT_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.handle_hit(Hit::Category(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    if (NODE_DUR_BASE..NODE_DUR_BASE + 4).contains(&node_id) {
        let idx = (node_id - NODE_DUR_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.handle_hit(Hit::Duration(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    match node_id {
        NODE_PREV_SNIPPET => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::PrevSnippet);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_NEXT_SNIPPET => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::NextSnippet);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_RESTART_BTN => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::RestartBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_QUICK_PRIMARY => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::QuickActionPrimary);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_QUICK_SECONDARY => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::QuickActionSecondary);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_TYPING_AREA => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.handle_hit(Hit::TypingArea);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(text) => {
                eng.type_text_semantic(text, now_ns);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SNIPPET_COUNTER
        | NODE_KPI_WPM
        | NODE_KPI_ACCURACY
        | NODE_KPI_TIMER
        | NODE_KPI_PB
        | NODE_TARGET_PREVIEW
        | NODE_PRACTICE_CHART
        | NODE_PRACTICE_SIDE => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_analytics_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if (NODE_HISTORY_ROW_BASE..NODE_HISTORY_ROW_BASE + 6).contains(&node_id) {
        let row = (node_id - NODE_HISTORY_ROW_BASE) as usize;
        if row >= eng.history.len().min(6) {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                eng.handle_hit(Hit::HistoryRow(row));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    match node_id {
        NODE_CLEAR_STATS => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::ClearHistoryBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_ANA_KPI_BEST
        | NODE_ANA_KPI_AVG
        | NODE_ANA_KPI_ACC
        | NODE_ANA_KPI_VOL
        | NODE_HISTORY_LIST
        | NODE_ANA_CHART
        | NODE_ANA_PB_MATRIX
        | NODE_ANA_HEATMAP => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

fn handle_drills_act(
    eng: &mut TypeFlowEngine,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    if (NODE_DRILL_FILTER_BASE..NODE_DRILL_FILTER_BASE + 5).contains(&node_id) {
        let idx = (node_id - NODE_DRILL_FILTER_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                eng.handle_hit(Hit::DrillFilter(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    if (NODE_TEMPLATE_BASE..NODE_TEMPLATE_BASE + 3).contains(&node_id) {
        let idx = (node_id - NODE_TEMPLATE_BASE) as usize;
        return match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::QuickTemplate(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    if (NODE_DRILL_ROW_BASE..NODE_DRILL_ROW_BASE + DRILL_VISIBLE_ROWS as u32).contains(&node_id) {
        let vis_row = (node_id - NODE_DRILL_ROW_BASE) as usize;
        let abs_row = eng.drill_scroll.saturating_add(vis_row);
        if abs_row >= eng.filtered_drills().len() {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                eng.handle_hit(Hit::DrillRow(vis_row));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }
    match node_id {
        NODE_EDITOR_TITLE => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.handle_hit(Hit::EditorTitle);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(text) => {
                eng.set_editor_title(text);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_EDITOR_BODY => match action {
            SemanticAction::Focus | SemanticAction::Invoke => {
                eng.handle_hit(Hit::EditorBody);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(text) => {
                eng.set_editor_body(text);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_SAVE_CUSTOM => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::SaveCustomBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_PRACTICE_DRILL => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::PracticeDrillBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_NEW_CUSTOM => match action {
            SemanticAction::Invoke => {
                eng.handle_hit(Hit::NewCustomBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NODE_DRILLS_LIST => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use app_semantic::{ST_CHECKED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED};
    use crate::layout::{WIN_H, WIN_W};

    fn assert_unique_interactive_labels(tree: &SemanticTree) {
        let mut seen: Vec<&str> = Vec::new();
        for n in tree.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(
                    !seen.contains(&n.label.as_str()),
                    "duplicate interactive label '{}' (id={})",
                    n.label,
                    n.id
                );
                seen.push(&n.label);
            }
        }
    }

    #[test]
    fn semantic_tree_valid_across_all_views_and_states() {
        let mut eng = TypeFlowEngine::new();
        let t0 = 1_000_000_000u64;

        // 1. Practice Ready (default)
        let tree_ready = build_semantic_tree(&eng, t0);
        tree_ready.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&tree_ready);
        assert!(tree_ready.len() >= 25);
        assert_eq!(tree_ready.find(NODE_TAB_PRACTICE).unwrap().states & ST_SELECTED, ST_SELECTED);
        assert!(tree_ready.find(NODE_TARGET_PREVIEW).unwrap().value.starts_with("the quiet rhythm"));

        // 2. Practice Running (via semantic SetValue on TypingArea)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TYPING_AREA, SemanticAction::SetValue("the quiet"), t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.phase, SessionPhase::Running);
        let tree_running = build_semantic_tree(&eng, t0 + 2_000_000_000);
        tree_running.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&tree_running);
        assert!(tree_running.find(NODE_KPI_WPM).unwrap().value.contains("wpm"));
        assert!(tree_running.find(NODE_TYPING_AREA).unwrap().value.contains("Typed 9/"));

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
        tree_finished.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&tree_finished);
        assert_eq!(tree_finished.find(NODE_QUICK_PRIMARY).unwrap().label, "Retry Run");
        assert!(tree_finished.find(NODE_PRACTICE_SIDE).unwrap().value.contains("Net"));

        // 4. Analytics view (default + armed clear + empty history)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_ANALYTICS, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        let tree_ana = build_semantic_tree(&eng, t0);
        tree_ana.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&tree_ana);
        assert!(tree_ana.find(NODE_HISTORY_ROW_BASE).is_some());
        assert!(tree_ana.find(NODE_ANA_PB_MATRIX).unwrap().value.contains("Prose:"));

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CLEAR_STATS, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.confirm_clear);
        let tree_ana_confirm = build_semantic_tree(&eng, t0);
        tree_ana_confirm.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree_ana_confirm.find(NODE_CLEAR_STATS).unwrap().label, "Confirm Clear Stats");

        assert_eq!(
            handle_semantic_act(&mut eng, NODE_CLEAR_STATS, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert!(eng.history.is_empty());
        let tree_ana_empty = build_semantic_tree(&eng, t0);
        tree_ana_empty.assert_valid(WIN_W as i32, WIN_H as i32);
        assert!(tree_ana_empty.find(NODE_HISTORY_ROW_BASE).is_none());

        // 5. Drills view (default + scrolled + focused editor)
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_DRILLS, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        eng.scroll_drills(4);
        eng.editor_focus = EditorFocus::Body;
        let tree_drills = build_semantic_tree(&eng, t0);
        tree_drills.assert_valid(WIN_W as i32, WIN_H as i32);
        assert_unique_interactive_labels(&tree_drills);
        assert_ne!(tree_drills.find(NODE_EDITOR_BODY).unwrap().states & ST_FOCUSED, 0);
        assert!(tree_drills.find(NODE_DRILLS_LIST).unwrap().value.contains("Showing 5-"));
    }

    #[test]
    fn semantic_act_invoke_toggle_select_setvalue_focus_and_notfound() {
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
        let rust_tree = build_semantic_tree(&eng, t0);
        assert_eq!(rust_tree.find(NODE_TOGGLE_PUNCT).unwrap().label, "Auto-Indent");
        assert_eq!(rust_tree.find(NODE_TOGGLE_PUNCT).unwrap().states & ST_CHECKED, 0);

        // Invoke Next Passage & Duration 60s
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_NEXT_SNIPPET, SemanticAction::Invoke, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.current_snippet_index(), 1);
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_DUR_BASE + 2, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        assert_eq!(eng.duration, DurationMode::Sec60);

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

        // Switch to Drills, Focus + SetValue on editor fields, Save & Practice!
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TAB_DRILLS, SemanticAction::Select, t0),
            SemanticOutcome::Ok
        );
        // NODE_TOGGLE_PUNCT is handled globally regardless of active tab
        let before_mod = if eng.category.is_code() { eng.auto_indent } else { eng.punct_enabled };
        assert_eq!(
            handle_semantic_act(&mut eng, NODE_TOGGLE_PUNCT, SemanticAction::Toggle, t0),
            SemanticOutcome::Ok
        );
        let after_mod = if eng.category.is_code() { eng.auto_indent } else { eng.punct_enabled };
        assert_ne!(before_mod, after_mod);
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
}
