//! OS-Native Semantic Control v3 tree builder, declarative command catalog, schema generator,
//! and direct `OP_SEMANTIC_ACT` router for DiskBench.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, LogActor,
    Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_INVOKE,
    CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_BUSY, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE,
    ST_SELECTED, ST_VISIBLE,
};
use gui_core::Rect;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    ascii_contains_ci, ascii_lower_trim, format_delta_pct, format_iops, format_latency_us,
    format_mbps_x100, format_u64_commas, layout, now_ms, Action, AppState, BenchmarkRun,
    DataPattern, DisplayUnit, Hit, IoMetric, Tab, TestKind, REFERENCE_TIERS, VISIBLE_HISTORY_ROWS,
};

/// Stable semantic node IDs across all 3 DiskBench views.
/// (`NID_APP_CTL = 1` is reserved by `app_semantic`.)
#[allow(dead_code)]
pub mod sem_id {
    // 10..29: Top-level navigation & volume header
    pub const TAB_BENCH: u32 = 10;
    pub const TAB_CHARTS: u32 = 11;
    pub const TAB_HISTORY: u32 = 12;
    pub const VOLUME_BTN: u32 = 20;

    // 30..59: Toolbar, unit switches, profile triggers, history actions
    pub const RUN_ALL: u32 = 30;
    pub const PASSES: u32 = 31;
    pub const SIZE: u32 = 32;
    pub const PATTERN: u32 = 33;
    pub const UNIT_MBPS: u32 = 34;
    pub const UNIT_IOPS: u32 = 35;
    pub const UNIT_LAT: u32 = 36;
    pub const EXPORT: u32 = 37;

    pub const RUN_SEQ1M: u32 = 40;
    pub const RUN_SEQ128K: u32 = 41;
    pub const RUN_RND4K: u32 = 42;
    pub const RUN_RND64K: u32 = 43;
    pub const CHARTS_BASELINE: u32 = 44;

    pub const HIST_LOAD: u32 = 50;
    pub const HIST_BASE: u32 = 51;
    pub const HIST_DEL: u32 = 52;
    pub const HIST_EXPORT: u32 = 53;
    pub const HIST_PRESETS: u32 = 54;
    pub const HIST_SCROLL_UP: u32 = 55;
    pub const HIST_SCROLL_DOWN: u32 = 56;

    // 60..79: Textboxes / inputs
    pub const HIST_FILTER: u32 = 60;

    // 80..119: Visible list rows (up to VISIBLE_HISTORY_ROWS = 8, children of HIST_LIST)
    pub const HIST_ROW_BASE: u32 = 80;

    // 120..139: Output, metric readout, chart summary, scroll container, and status nodes
    pub const STATUS: u32 = 120;
    pub const READ_BASE: u32 = 121; // 121..=124 (SEQ1M..RND64K Read)
    pub const WRITE_BASE: u32 = 125; // 125..=128 (SEQ1M..RND64K Write)
    pub const WORKLOAD_CHART: u32 = 129;
    pub const STORAGE_INDEX: u32 = 130;
    pub const CHARTS_COMPARISON: u32 = 131;
    pub const CHARTS_LATENCY: u32 = 132;
    pub const CHARTS_TIERS: u32 = 133;
    pub const HIST_LIST: u32 = 134;
    pub const HIST_DETAIL: u32 = 135;
}

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "tab",
        args: "<benchmark|charts|history>",
        summary: "Switch active DiskBench view tab",
    },
    CommandSpec {
        verb: "run",
        args: "<all|seq1m|seq128k|rnd4k|rnd64k>",
        summary: "Start all benchmarks or a single storage profile",
    },
    CommandSpec {
        verb: "stop",
        args: "",
        summary: "Stop currently running benchmark",
    },
    CommandSpec {
        verb: "passes",
        args: "<1..5|+N|-N|inc|dec|cycle>",
        summary: "Configure benchmark pass count",
    },
    CommandSpec {
        verb: "size",
        args: "<1..16|+N|-N|inc|dec|cycle>",
        summary: "Configure benchmark file size in MiB",
    },
    CommandSpec {
        verb: "pattern",
        args: "<random|zero|mixed|cycle>",
        summary: "Select benchmark write payload pattern",
    },
    CommandSpec {
        verb: "unit",
        args: "<mbps|iops|latency|cycle>",
        summary: "Switch display metric unit",
    },
    CommandSpec {
        verb: "volume.refresh",
        args: "",
        summary: "Refresh /home volume space statistics",
    },
    CommandSpec {
        verb: "export",
        args: "",
        summary: "Export and copy benchmark text report",
    },
    CommandSpec {
        verb: "baseline",
        args: "<next|prev|1..N|NAME>",
        summary: "Cycle or select baseline comparison run",
    },
    CommandSpec {
        verb: "history.filter",
        args: "[QUERY]",
        summary: "Filter saved history runs (empty clears)",
    },
    CommandSpec {
        verb: "history.select",
        args: "<1..N|next|prev|top|bottom>",
        summary: "Select saved history entry",
    },
    CommandSpec {
        verb: "history.load",
        args: "[1..N]",
        summary: "Load selected or indexed history run into Benchmark view",
    },
    CommandSpec {
        verb: "history.baseline",
        args: "[1..N]",
        summary: "Set selected or indexed history run as baseline",
    },
    CommandSpec {
        verb: "history.delete",
        args: "",
        summary: "Delete currently selected history entry",
    },
    CommandSpec {
        verb: "history.presets",
        args: "",
        summary: "Restore reference baseline presets",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|pageup|pagedown|top|bottom|+N|-N|=N>",
        summary: "Scroll history table list",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available DiskBench commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full benchmark and volume status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DiskBench.
pub fn schema_json(state: &AppState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("diskbench", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`
/// (used when bridging `dispatch_semantic_act_logged` with `AppState.sem_log`).
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger) {
    for e in src.entries() {
        for _ in 0..e.repeat_count.max(1) {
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
                &e.detail,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn push_button_rich(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    value: &str,
    enabled: bool,
    selected: bool,
    focused: bool,
    extra_caps: u16,
) {
    let mut st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | extra_caps;
    if enabled {
        st |= ST_ENABLED;
    }
    if selected {
        st |= ST_SELECTED;
    }
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::Button, st, rect, label, value);
}

#[allow(clippy::too_many_arguments)]
fn push_slider_rich(
    tree: &mut SemanticTree,
    id: u32,
    rect: Rect,
    label: &str,
    value: &str,
    enabled: bool,
    focused: bool,
) {
    let mut st =
        ST_VISIBLE | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE | CAP_TOGGLE;
    if enabled {
        st |= ST_ENABLED;
    }
    if focused {
        st |= ST_FOCUSED;
    }
    tree.push(id, Role::Slider, st, rect, label, value);
}

fn format_metric_semantic(m: IoMetric, active_phase: bool, phase_pct: u32) -> String {
    if active_phase {
        return format!("Testing {phase_pct}%...");
    }
    if !m.is_measured() {
        return String::from("Not run yet");
    }
    format!(
        "{} MB/s | {} IOPS | {}",
        format_mbps_x100(m.mbps_x100),
        format_iops(m.iops),
        format_latency_us(m.avg_lat_us)
    )
}

fn unique_run_label(run: &BenchmarkRun, is_base: bool) -> String {
    let base_prefix = if is_base { "[B] " } else { "" };
    if run.label.contains('#') {
        format!("{base_prefix}{}", run.label)
    } else {
        format!("{base_prefix}{} (#{})", run.label, run.id)
    }
}

/// Builds the complete, deterministic, host-testable OS-Native Semantic Control v3 tree for DiskBench.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let focused = state.focused_node;

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = state.status_summary();
    tree.app_control(layout::APP_CTL_RECT, "DiskBench Control", &ctl_summary);

    // 1. Header Navigation Tabs
    tree.tab(
        sem_id::TAB_BENCH,
        layout::tab_rect(Tab::Benchmark),
        "Benchmark",
        state.tab == Tab::Benchmark,
        focused == Some(sem_id::TAB_BENCH),
    );
    tree.tab(
        sem_id::TAB_CHARTS,
        layout::tab_rect(Tab::Charts),
        "Charts",
        state.tab == Tab::Charts,
        focused == Some(sem_id::TAB_CHARTS),
    );
    tree.tab(
        sem_id::TAB_HISTORY,
        layout::tab_rect(Tab::History),
        "History",
        state.tab == Tab::History,
        focused == Some(sem_id::TAB_HISTORY),
    );

    // 2. Volume Badge Button (clickable to refresh statfs)
    let vol_val = format!(
        "{} | {}/{} MiB free ({}% used){}",
        state.volume.fs_type,
        state.volume.free_mib(),
        state.volume.total_mib(),
        state.volume.used_pct(),
        if state.volume.read_only { " [RO]" } else { "" }
    );
    push_button_rich(
        &mut tree,
        sem_id::VOLUME_BTN,
        layout::VOLUME_BADGE,
        "Refresh Volume /home",
        &vol_val,
        true,
        false,
        focused == Some(sem_id::VOLUME_BTN),
        0,
    );

    let run_label = if state.progress.running {
        "Stop Benchmark"
    } else {
        "Run All Benchmarks"
    };
    let run_val = if state.progress.running {
        state.progress.detail.clone()
    } else {
        format!(
            "{} MiB x {}x {}",
            state.config.size_mib,
            state.config.passes,
            state.config.pattern.short()
        )
    };
    let run_extra = if state.progress.running { ST_BUSY } else { 0 };

    match state.tab {
        Tab::Benchmark => {
            let idle = !state.progress.running;
            push_button_rich(
                &mut tree,
                sem_id::RUN_ALL,
                layout::RUN_ALL_BTN,
                run_label,
                &run_val,
                true,
                state.progress.running,
                focused == Some(sem_id::RUN_ALL),
                run_extra,
            );
            push_slider_rich(
                &mut tree,
                sem_id::PASSES,
                layout::PASSES_BTN,
                "Passes",
                &format!("{}x", state.config.passes),
                idle,
                focused == Some(sem_id::PASSES),
            );
            push_slider_rich(
                &mut tree,
                sem_id::SIZE,
                layout::SIZE_BTN,
                "Test Size",
                &format!("{} MiB", state.config.size_mib),
                idle,
                focused == Some(sem_id::SIZE),
            );
            push_button_rich(
                &mut tree,
                sem_id::PATTERN,
                layout::PATTERN_BTN,
                "Data Pattern",
                state.config.pattern.label(),
                idle,
                false,
                focused == Some(sem_id::PATTERN),
                CAP_TOGGLE | CAP_SET_VALUE,
            );
            push_unit_buttons(&mut tree, state.config.unit, focused);
            push_button_rich(
                &mut tree,
                sem_id::EXPORT,
                layout::EXPORT_BTN,
                "Copy Report",
                "",
                true,
                false,
                focused == Some(sem_id::EXPORT),
                0,
            );

            // 4 Profile trigger buttons + 8 structured Read/Write output readouts
            for kind in TestKind::ALL {
                let idx = kind.index();
                let res = state.active_run.results[idx];
                let is_active = state.progress.running && state.progress.active_test == Some(kind);
                let btn_id = sem_id::RUN_SEQ1M + idx as u32;
                push_button_rich(
                    &mut tree,
                    btn_id,
                    layout::row_btn_rect(kind),
                    &format!("Run {}", kind.short_name()),
                    kind.sub_label(),
                    true,
                    is_active,
                    focused == Some(btn_id),
                    CAP_SELECT | if is_active { ST_BUSY } else { 0 },
                );

                let r_val = format_metric_semantic(
                    res.read,
                    is_active && !state.progress.is_write,
                    state.progress.phase_pct,
                );
                tree.label_val(
                    sem_id::READ_BASE + idx as u32,
                    layout::row_read_rect(kind),
                    &format!("{} Read", kind.short_name()),
                    &r_val,
                );

                let w_val = format_metric_semantic(
                    res.write,
                    is_active && state.progress.is_write,
                    state.progress.phase_pct,
                );
                tree.label_val(
                    sem_id::WRITE_BASE + idx as u32,
                    layout::row_write_rect(kind),
                    &format!("{} Write", kind.short_name()),
                    &w_val,
                );
            }

            // Bottom split readouts: Workload Chart & Storage Index
            let max_v = state.active_run.max_value(state.config.unit);
            let peak_str = match state.config.unit {
                DisplayUnit::Mbps => format!("{} MB/s", format_mbps_x100(max_v)),
                DisplayUnit::Iops => format!("{} IOPS", format_iops(max_v)),
                DisplayUnit::LatencyUs => format_latency_us(max_v),
            };
            let chart_val = format!("Peak {} | Run: {}", peak_str, state.active_run.label);
            tree.panel(
                sem_id::WORKLOAD_CHART,
                layout::BENCH_CHART_CARD,
                &format!("Workload Chart ({})", state.config.unit.label()),
                &chart_val,
            );

            let run_kind = if state.progress.running {
                "RUNNING"
            } else if state.active_run.is_real {
                "REAL"
            } else {
                "SAMPLE REF"
            };
            let idx_val = if state.progress.running {
                format!(
                    "Running {}% | {} | {}",
                    state.progress.overall_pct, state.progress.detail, state.volume.label
                )
            } else {
                format!(
                    "{} pts ({}) | {} | {} | {}",
                    format_u64_commas(state.active_run.composite_score() as u64),
                    state.active_run.storage_tier(),
                    run_kind,
                    state.active_run.label,
                    if state.active_run.verified {
                        "Verified"
                    } else {
                        "Mismatch"
                    }
                )
            };
            tree.panel(
                sem_id::STORAGE_INDEX,
                layout::BENCH_HEALTH_CARD,
                "Storage Index",
                &idx_val,
            );
        }
        Tab::Charts => {
            let base = state.baseline_run();
            push_button_rich(
                &mut tree,
                sem_id::CHARTS_BASELINE,
                layout::CHARTS_BASELINE_BTN,
                "Compare Baseline",
                &format!("vs {}", base.label),
                !state.history.is_empty(),
                false,
                focused == Some(sem_id::CHARTS_BASELINE),
                CAP_TOGGLE | CAP_SET_VALUE | CAP_ADJUST,
            );
            push_button_rich(
                &mut tree,
                sem_id::EXPORT,
                layout::CHARTS_EXPORT_BTN,
                "Copy Report",
                "",
                true,
                false,
                focused == Some(sem_id::EXPORT),
                0,
            );
            push_unit_buttons(&mut tree, state.config.unit, focused);
            push_button_rich(
                &mut tree,
                sem_id::RUN_ALL,
                layout::CHARTS_RUN_BTN,
                run_label,
                &run_val,
                true,
                state.progress.running,
                focused == Some(sem_id::RUN_ALL),
                run_extra,
            );

            // Comparison deltas summary
            let u = state.config.unit;
            let d0 = format_delta_pct(
                state.active_run.results[0].read.value_for_unit(u),
                base.results[0].read.value_for_unit(u),
            );
            let d1 = format_delta_pct(
                state.active_run.results[1].read.value_for_unit(u),
                base.results[1].read.value_for_unit(u),
            );
            let d2 = format_delta_pct(
                state.active_run.results[2].read.value_for_unit(u),
                base.results[2].read.value_for_unit(u),
            );
            let d3 = format_delta_pct(
                state.active_run.results[3].read.value_for_unit(u),
                base.results[3].read.value_for_unit(u),
            );
            let cmp_val = format!(
                "vs {} | SEQ1M {} | 128K {} | RND4K {} | 64K {}",
                base.label, d0, d1, d2, d3
            );
            tree.panel(
                sem_id::CHARTS_COMPARISON,
                layout::CHARTS_MAIN_CARD,
                "Active vs Baseline Comparison",
                &cmp_val,
            );

            let r0 = state.active_run.results[0];
            let r2 = state.active_run.results[2];
            let lat_val = format!(
                "SEQ1M {}/{} | RND4K {}/{} ({}/{} IOPS)",
                format_latency_us(r0.read.avg_lat_us),
                format_latency_us(r0.write.avg_lat_us),
                format_latency_us(r2.read.avg_lat_us),
                format_latency_us(r2.write.avg_lat_us),
                format_iops(r2.read.iops),
                format_iops(r2.write.iops)
            );
            tree.panel(
                sem_id::CHARTS_LATENCY,
                layout::CHARTS_LAT_CARD,
                "Latency & IOPS Breakdown",
                &lat_val,
            );

            let show_rnd4k = state.config.unit != DisplayUnit::Mbps;
            let active_val = if show_rnd4k {
                state.active_run.results[2].read.mbps_x100
            } else {
                state.active_run.results[0].read.mbps_x100
            };
            let mut rank = 1usize;
            for tier in &REFERENCE_TIERS {
                let tv = if show_rnd4k {
                    tier.rnd4k_read_x100
                } else {
                    tier.seq1m_read_x100
                };
                if tv > active_val {
                    rank += 1;
                }
            }
            let tier_lbl = if show_rnd4k {
                "RND4K Read vs Storage Tiers"
            } else {
                "SEQ1M Read vs Storage Tiers"
            };
            let tier_val = format!(
                "This Run: {} MB/s ({}) | Rank #{} of 5",
                format_mbps_x100(active_val),
                state.active_run.storage_tier(),
                rank
            );
            tree.panel(
                sem_id::CHARTS_TIERS,
                layout::CHARTS_TIER_CARD,
                tier_lbl,
                &tier_val,
            );
        }
        Tab::History => {
            let has_hist = !state.history.is_empty();
            let filtered = state.filtered_history_indices();
            push_button_rich(
                &mut tree,
                sem_id::HIST_LOAD,
                layout::HIST_LOAD_BTN,
                "Load Selected Run",
                "",
                has_hist,
                false,
                focused == Some(sem_id::HIST_LOAD),
                0,
            );
            push_button_rich(
                &mut tree,
                sem_id::HIST_BASE,
                layout::HIST_BASE_BTN,
                "Set as Baseline",
                "",
                has_hist,
                false,
                focused == Some(sem_id::HIST_BASE),
                0,
            );
            push_button_rich(
                &mut tree,
                sem_id::HIST_DEL,
                layout::HIST_DEL_BTN,
                "Delete Selected Run",
                "",
                state.history.len() > 1,
                false,
                focused == Some(sem_id::HIST_DEL),
                0,
            );
            push_button_rich(
                &mut tree,
                sem_id::HIST_EXPORT,
                layout::HIST_EXPORT_BTN,
                "Export Selected Report",
                "",
                has_hist,
                false,
                focused == Some(sem_id::HIST_EXPORT),
                0,
            );
            push_button_rich(
                &mut tree,
                sem_id::HIST_PRESETS,
                layout::HIST_PRESETS_BTN,
                "Restore Reference Presets",
                "",
                true,
                false,
                focused == Some(sem_id::HIST_PRESETS),
                0,
            );
            tree.textbox(
                sem_id::HIST_FILTER,
                layout::HIST_FILTER_BOX,
                "Filter History",
                &state.history_filter,
                focused == Some(sem_id::HIST_FILTER),
            );
            push_button_rich(
                &mut tree,
                sem_id::RUN_ALL,
                layout::HIST_RUN_BTN,
                run_label,
                &run_val,
                true,
                state.progress.running,
                focused == Some(sem_id::RUN_ALL),
                run_extra,
            );
            push_button_rich(
                &mut tree,
                sem_id::HIST_SCROLL_UP,
                layout::HIST_SCROLL_UP,
                "Scroll History Up",
                "",
                state.history_scroll > 0,
                false,
                focused == Some(sem_id::HIST_SCROLL_UP),
                0,
            );
            push_button_rich(
                &mut tree,
                sem_id::HIST_SCROLL_DOWN,
                layout::HIST_SCROLL_DOWN,
                "Scroll History Down",
                "",
                state.can_scroll_history_down(),
                false,
                focused == Some(sem_id::HIST_SCROLL_DOWN),
                0,
            );

            let list_summary = format!(
                "{} shown / {} total | Selected: {}",
                filtered.len(),
                state.history.len(),
                state
                    .history
                    .get(state.selected_history)
                    .map(|r| r.label.as_str())
                    .unwrap_or("None")
            );
            tree.scrollarea(
                sem_id::HIST_LIST,
                layout::HIST_TABLE_CARD,
                "Saved Benchmark Runs",
                &list_summary,
            );

            for vis in 0..VISIBLE_HISTORY_ROWS {
                let pos = state.history_scroll + vis;
                let Some(&orig_idx) = filtered.get(pos) else {
                    break;
                };
                let run = &state.history[orig_idx];
                let row_id = sem_id::HIST_ROW_BASE + vis as u32;
                let is_base = orig_idx == state.baseline_idx;
                let is_sel = orig_idx == state.selected_history;
                let lbl = unique_run_label(run, is_base);
                let val = format!(
                    "{} | {} pts | SEQ1M {}/{} | RND4K {}/{}",
                    if run.is_real { "REAL" } else { "REF" },
                    format_u64_commas(run.composite_score() as u64),
                    format_mbps_x100(run.results[0].read.mbps_x100),
                    format_mbps_x100(run.results[0].write.mbps_x100),
                    format_mbps_x100(run.results[2].read.mbps_x100),
                    format_mbps_x100(run.results[2].write.mbps_x100),
                );
                let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE;
                if is_sel {
                    st |= ST_SELECTED;
                }
                if focused == Some(row_id) {
                    st |= ST_FOCUSED;
                }
                tree.push_child(
                    row_id,
                    sem_id::HIST_LIST,
                    Role::ListItem,
                    st,
                    layout::hist_row_rect(vis),
                    &lbl,
                    &val,
                );
            }

            let detail_val = if let Some(run) = state.history.get(state.selected_history) {
                format!(
                    "{} ({}) | {} pts | SEQ1M {}/{} | RND4K {}/{}",
                    run.label,
                    run.storage_tier(),
                    format_u64_commas(run.composite_score() as u64),
                    format_mbps_x100(run.results[0].read.mbps_x100),
                    format_mbps_x100(run.results[0].write.mbps_x100),
                    format_mbps_x100(run.results[2].read.mbps_x100),
                    format_mbps_x100(run.results[2].write.mbps_x100),
                )
            } else {
                String::from("No saved run selected")
            };
            tree.panel(
                sem_id::HIST_DETAIL,
                layout::HIST_DETAIL_CARD,
                "Selected Run Detail",
                &detail_val,
            );
        }
    }

    // Always publish Status Bar last so LLM can read the latest action result directly
    tree.label_val(
        sem_id::STATUS,
        layout::STATUS_BAR,
        "Status",
        &state.status_msg,
    );

    tree
}

fn push_unit_buttons(tree: &mut SemanticTree, active_unit: DisplayUnit, focused: Option<u32>) {
    push_button_rich(
        tree,
        sem_id::UNIT_MBPS,
        layout::unit_seg_rect(DisplayUnit::Mbps),
        "Unit MB/s",
        "",
        true,
        active_unit == DisplayUnit::Mbps,
        focused == Some(sem_id::UNIT_MBPS),
        CAP_SELECT | CAP_TOGGLE,
    );
    push_button_rich(
        tree,
        sem_id::UNIT_IOPS,
        layout::unit_seg_rect(DisplayUnit::Iops),
        "Unit IOPS",
        "",
        true,
        active_unit == DisplayUnit::Iops,
        focused == Some(sem_id::UNIT_IOPS),
        CAP_SELECT | CAP_TOGGLE,
    );
    push_button_rich(
        tree,
        sem_id::UNIT_LAT,
        layout::unit_seg_rect(DisplayUnit::LatencyUs),
        "Unit Latency",
        "",
        true,
        active_unit == DisplayUnit::LatencyUs,
        focused == Some(sem_id::UNIT_LAT),
        CAP_SELECT | CAP_TOGGLE,
    );
}

fn parse_leading_u32(s: &str) -> Option<u32> {
    let trimmed = s.trim();
    let mut val: u32 = 0;
    let mut digits = 0usize;
    for ch in trimmed.chars() {
        if let Some(d) = ch.to_digit(10) {
            val = val.saturating_mul(10).saturating_add(d);
            digits += 1;
        } else {
            break;
        }
    }
    if digits > 0 { Some(val) } else { None }
}

fn parse_pattern_input(s: &str) -> Option<DataPattern> {
    let lower = ascii_lower_trim(s);
    match lower.as_str() {
        "rand" | "random" => Some(DataPattern::Random),
        "zero" | "0" | "0x00" | "zero 0x00" | "zerofill" | "zero-fill" => {
            Some(DataPattern::ZeroFill)
        }
        "mix" | "mixed" | "55/aa" | "mixed 55/aa" => Some(DataPattern::Mixed),
        _ => None,
    }
}

fn parse_baseline_input(history: &[BenchmarkRun], raw: &str) -> Option<usize> {
    let q = ascii_lower_trim(raw);
    let q = q.strip_prefix("vs ").unwrap_or(&q).trim();
    if q.is_empty() || history.is_empty() {
        return None;
    }
    if let Ok(n) = q.parse::<usize>() {
        if n >= 1 && n <= history.len() {
            return Some(n - 1);
        }
    }
    history
        .iter()
        .position(|r| ascii_contains_ci(&r.label, q))
}

fn apply_history_scroll(state: &mut AppState, arg: &str) -> bool {
    let s = arg.trim();
    if s.is_empty() {
        return false;
    }
    let max_scroll = state
        .filtered_history_len()
        .saturating_sub(VISIBLE_HISTORY_ROWS) as i32;
    if verb_eq(s, "up") {
        state.scroll_history_by(-1);
        return true;
    }
    if verb_eq(s, "down") {
        state.scroll_history_by(1);
        return true;
    }
    if verb_eq(s, "pageup") || verb_eq(s, "page_up") || verb_eq(s, "pgup") {
        state.scroll_history_by(-(VISIBLE_HISTORY_ROWS as i32));
        return true;
    }
    if verb_eq(s, "pagedown") || verb_eq(s, "page_down") || verb_eq(s, "pgdn") {
        state.scroll_history_by(VISIBLE_HISTORY_ROWS as i32);
        return true;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        state.scroll_history_to(0);
        return true;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        state.scroll_history_to(max_scroll.max(0) as usize);
        return true;
    }
    if let Some(next) = parse_adjust_delta(s, state.history_scroll as i32, 1, 0, max_scroll) {
        state.scroll_history_to(next.max(0) as usize);
        return true;
    }
    false
}

fn handle_app_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, Action) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, Action::None);
    }
    let ts = now_ms();

    if verb_eq(verb, "tab") {
        let target = if verb_eq(args, "benchmark") || verb_eq(args, "bench") {
            Some(Tab::Benchmark)
        } else if verb_eq(args, "charts") || verb_eq(args, "chart") {
            Some(Tab::Charts)
        } else if verb_eq(args, "history") || verb_eq(args, "hist") {
            Some(Tab::History)
        } else {
            None
        };
        if let Some(t) = target {
            state.switch_tab(t);
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "tab", t.title(), &state.status_msg);
            return (SemanticOutcome::Ok, Action::Redraw);
        }
        return (SemanticOutcome::Unsupported, Action::None);
    }

    if verb_eq(verb, "run") {
        let a = args.trim();
        let act = if a.is_empty() || verb_eq(a, "all") {
            if state.progress.running {
                return (SemanticOutcome::Unsupported, Action::None);
            }
            state.tab = Tab::Benchmark;
            Action::StartAll
        } else {
            let kind = if verb_eq(a, "seq1m") {
                Some(TestKind::Seq1M)
            } else if verb_eq(a, "seq128k") {
                Some(TestKind::Seq128K)
            } else if verb_eq(a, "rnd4k") {
                Some(TestKind::Rnd4K)
            } else if verb_eq(a, "rnd64k") {
                Some(TestKind::Rnd64K)
            } else {
                None
            };
            let Some(k) = kind else {
                return (SemanticOutcome::Unsupported, Action::None);
            };
            if state.progress.running {
                return (SemanticOutcome::Unsupported, Action::None);
            }
            state.tab = Tab::Benchmark;
            Action::StartSingle(k)
        };
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "run", if a.is_empty() { "all" } else { a }, "start");
        return (SemanticOutcome::Ok, act);
    }

    if verb_eq(verb, "stop") {
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "stop", "benchmark", "stop");
        if state.progress.running {
            return (SemanticOutcome::Ok, Action::StopBench);
        }
        state.status_msg = String::from("No benchmark currently running");
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "passes") {
        if state.progress.running {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") {
            state.config.cycle_passes();
        } else if a.bytes().all(|b| b.is_ascii_digit()) {
            let Some(n) = a.parse::<u32>().ok().filter(|n| (1..=5).contains(n)) else {
                return (SemanticOutcome::Unsupported, Action::None);
            };
            state.config.passes = n;
        } else if let Some(n) = parse_adjust_delta(a, state.config.passes as i32, 1, 1, 5) {
            state.config.passes = n as u32;
        } else if let Some(n) = parse_leading_u32(a).filter(|n| (1..=5).contains(n)) {
            state.config.passes = n;
        } else {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        state.status_msg = format!("Pass count set to {}x", state.config.passes);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "passes",
            "config",
            &format!("{}x", state.config.passes),
        );
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "size") {
        if state.progress.running {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") {
            state.config.cycle_size();
        } else if a.bytes().all(|b| b.is_ascii_digit()) {
            let Some(n) = a.parse::<u32>().ok().filter(|n| (1..=16).contains(n)) else {
                return (SemanticOutcome::Unsupported, Action::None);
            };
            state.config.size_mib = n;
        } else if let Some(n) = parse_adjust_delta(a, state.config.size_mib as i32, 1, 1, 16) {
            state.config.size_mib = n as u32;
        } else if let Some(n) = parse_leading_u32(a).filter(|n| (1..=16).contains(n)) {
            state.config.size_mib = n;
        } else {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        state.status_msg = format!("Test file size set to {} MiB", state.config.size_mib);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "size",
            "config",
            &format!("{} MiB", state.config.size_mib),
        );
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "pattern") {
        if state.progress.running {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") {
            state.config.cycle_pattern();
        } else if let Some(p) = parse_pattern_input(a) {
            state.config.pattern = p;
        } else {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        state.status_msg = format!("Test pattern set to {}", state.config.pattern.label());
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "pattern",
            "config",
            state.config.pattern.label(),
        );
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "unit") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "cycle") {
            state.config.cycle_unit();
        } else if verb_eq(a, "mbps") || verb_eq(a, "mb/s") {
            state.config.unit = DisplayUnit::Mbps;
        } else if verb_eq(a, "iops") {
            state.config.unit = DisplayUnit::Iops;
        } else if verb_eq(a, "latency") || verb_eq(a, "lat") || verb_eq(a, "us") {
            state.config.unit = DisplayUnit::LatencyUs;
        } else {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        state.status_msg = format!("Display unit switched to {}", state.config.unit.label());
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "unit", "display", state.config.unit.label());
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "volume.refresh") {
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "volume.refresh", "/home", "statfs");
        return (SemanticOutcome::Ok, Action::RefreshVolume);
    }

    if verb_eq(verb, "export") {
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "export", "report", "export report");
        return (SemanticOutcome::Ok, Action::ExportReport);
    }

    if verb_eq(verb, "baseline") {
        let a = args.trim();
        if state.history.is_empty() {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        if a.is_empty() || verb_eq(a, "next") {
            state.cycle_baseline();
        } else if verb_eq(a, "prev") {
            state.cycle_baseline_rev();
        } else if let Some(idx) = parse_baseline_input(&state.history, a) {
            state.baseline_idx = idx;
            let name = state.history[idx].label.clone();
            state.status_msg = format!("Comparing against '{}'", name);
        } else {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        let detail = state.baseline_run().label.clone();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "baseline", "charts", &detail);
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "history.filter") {
        state.set_history_filter(args.trim());
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "history.filter", "history", &state.history_filter);
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "history.select") {
        let a = args.trim();
        if a.is_empty() {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        if verb_eq(a, "next") {
            state.move_history_selection(1);
        } else if verb_eq(a, "prev") {
            state.move_history_selection(-1);
        } else if verb_eq(a, "top") || verb_eq(a, "first") {
            state.move_history_selection(-(state.history.len() as i32));
        } else if verb_eq(a, "bottom") || verb_eq(a, "last") {
            state.move_history_selection(state.history.len() as i32);
        } else if let Ok(one_based) = a.parse::<usize>() {
            let filtered = state.filtered_history_indices();
            if one_based == 0 || one_based > filtered.len() {
                return (SemanticOutcome::Unsupported, Action::None);
            }
            let pos = one_based - 1;
            state.selected_history = filtered[pos];
            if pos < state.history_scroll {
                state.history_scroll = pos;
            } else if pos >= state.history_scroll + VISIBLE_HISTORY_ROWS {
                state.history_scroll = pos + 1 - VISIBLE_HISTORY_ROWS;
            }
            state.clamp_history_scroll();
            if let Some(run) = state.history.get(state.selected_history) {
                state.status_msg = format!(
                    "Selected '{}' ({} pts, {})",
                    run.label,
                    format_u64_commas(run.composite_score() as u64),
                    run.storage_tier()
                );
            }
        } else {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "history.select", "history", &state.status_msg);
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "history.load") {
        let a = args.trim();
        if !a.is_empty() {
            let Ok(one_based) = a.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, Action::None);
            };
            let filtered = state.filtered_history_indices();
            if one_based == 0 || one_based > filtered.len() {
                return (SemanticOutcome::Unsupported, Action::None);
            }
            state.selected_history = filtered[one_based - 1];
        }
        if state.load_selected_history() {
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "history.load", "history", &state.active_run.label);
            return (SemanticOutcome::Ok, Action::Redraw);
        }
        return (SemanticOutcome::Unsupported, Action::None);
    }

    if verb_eq(verb, "history.baseline") {
        let a = args.trim();
        if !a.is_empty() {
            let Ok(one_based) = a.parse::<usize>() else {
                return (SemanticOutcome::Unsupported, Action::None);
            };
            let filtered = state.filtered_history_indices();
            if one_based == 0 || one_based > filtered.len() {
                return (SemanticOutcome::Unsupported, Action::None);
            }
            state.selected_history = filtered[one_based - 1];
        }
        if state.set_selected_as_baseline() {
            let detail = state.baseline_run().label.clone();
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "history.baseline", "history", &detail);
            return (SemanticOutcome::Ok, Action::Redraw);
        }
        return (SemanticOutcome::Unsupported, Action::None);
    }

    if verb_eq(verb, "history.delete") {
        if state.delete_selected_history() {
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "history.delete", "history", &state.status_msg);
            return (SemanticOutcome::Ok, Action::PersistHistory);
        }
        return (SemanticOutcome::Unsupported, Action::None);
    }

    if verb_eq(verb, "history.presets") {
        state.reset_starters();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "history.presets", "history", &state.status_msg);
        return (SemanticOutcome::Ok, Action::PersistHistory);
    }

    if verb_eq(verb, "scroll") {
        if apply_history_scroll(state, args) {
            state.status_msg = format!(
                "History scroll offset {}/{}",
                state.history_scroll,
                state
                    .filtered_history_len()
                    .saturating_sub(VISIBLE_HISTORY_ROWS)
            );
            state
                .sem_log
                .log_cmd(ts, LogActor::Agent, 0, "scroll", "history", &state.status_msg);
            return (SemanticOutcome::Ok, Action::Redraw);
        }
        return (SemanticOutcome::Unsupported, Action::None);
    }

    if verb_eq(verb, "help") {
        state.status_msg = String::from(
            "Commands: tab, run, stop, passes, size, pattern, unit, volume.refresh, export, baseline, history.filter/select/load/baseline/delete/presets, scroll, schema, status",
        );
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "help", "diskbench", "listed commands");
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(state);
        state.status_msg = format!("Schema v3: {} cmds, {}B json", COMMANDS.len(), js.len());
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "schema", "diskbench", &state.status_msg);
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    if verb_eq(verb, "status") {
        state.status_msg = state.status_summary();
        state
            .sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "diskbench", &state.status_msg);
        return (SemanticOutcome::Ok, Action::Redraw);
    }

    (SemanticOutcome::Unsupported, Action::None)
}

/// Pure host-testable semantic action dispatcher (all 8 `SemanticAction` variants)
/// returning `(SemanticOutcome, Action)` so the bare-metal event loop can run I/O cleanly.
pub fn handle_semantic_act_with_action(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Action) {
    // 0. Root App Control (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                handle_app_command(state, raw)
            }
            SemanticAction::Scroll(arg) => {
                if apply_history_scroll(state, arg) {
                    (SemanticOutcome::Ok, Action::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, Action::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(NID_APP_CTL);
                (SemanticOutcome::Ok, Action::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, Action::None),
        };
    }

    // 1. Always-present Header & Status nodes
    match node_id {
        sem_id::TAB_BENCH => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(Tab::Benchmark);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::TAB_BENCH);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            };
        }
        sem_id::TAB_CHARTS => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(Tab::Charts);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::TAB_CHARTS);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            };
        }
        sem_id::TAB_HISTORY => {
            return match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.switch_tab(Tab::History);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::TAB_HISTORY);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            };
        }
        sem_id::VOLUME_BTN => {
            return match action {
                SemanticAction::Invoke => {
                    state.focused_node = Some(sem_id::VOLUME_BTN);
                    (SemanticOutcome::Ok, Action::RefreshVolume)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::VOLUME_BTN);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            };
        }
        sem_id::RUN_ALL => {
            return match action {
                SemanticAction::Invoke => {
                    let act = state.apply_click(Hit::RunAll);
                    (SemanticOutcome::Ok, act)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::RUN_ALL);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            };
        }
        sem_id::STATUS => {
            return (SemanticOutcome::Unsupported, Action::None);
        }
        _ => {}
    }

    // 2. Shared controls on Benchmark & Charts tabs
    if matches!(state.tab, Tab::Benchmark | Tab::Charts) {
        match node_id {
            sem_id::UNIT_MBPS => {
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                        state.apply_click(Hit::UnitSeg(DisplayUnit::Mbps));
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = Some(sem_id::UNIT_MBPS);
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    _ => (SemanticOutcome::Unsupported, Action::None),
                };
            }
            sem_id::UNIT_IOPS => {
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                        state.apply_click(Hit::UnitSeg(DisplayUnit::Iops));
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = Some(sem_id::UNIT_IOPS);
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    _ => (SemanticOutcome::Unsupported, Action::None),
                };
            }
            sem_id::UNIT_LAT => {
                return match action {
                    SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle => {
                        state.apply_click(Hit::UnitSeg(DisplayUnit::LatencyUs));
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = Some(sem_id::UNIT_LAT);
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    _ => (SemanticOutcome::Unsupported, Action::None),
                };
            }
            sem_id::EXPORT => {
                return match action {
                    SemanticAction::Invoke => {
                        state.focused_node = Some(sem_id::EXPORT);
                        (SemanticOutcome::Ok, Action::ExportReport)
                    }
                    SemanticAction::Focus => {
                        state.focused_node = Some(sem_id::EXPORT);
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    _ => (SemanticOutcome::Unsupported, Action::None),
                };
            }
            _ => {}
        }
    }

    // 3. Per-Tab controls & read-only panels
    match state.tab {
        Tab::Benchmark => match node_id {
            sem_id::PASSES => match action {
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::PASSES);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Invoke | SemanticAction::Toggle if !state.progress.running => {
                    state.apply_click(Hit::PassesBtn);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Adjust(delta) if !state.progress.running => {
                    if let Some(n) =
                        parse_adjust_delta(delta, state.config.passes as i32, 1, 1, 5)
                    {
                        state.config.passes = n as u32;
                        state.focused_node = Some(sem_id::PASSES);
                        state.status_msg = format!("Pass count set to {}x", n);
                        (SemanticOutcome::Ok, Action::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                SemanticAction::SetValue(v) if !state.progress.running => {
                    if let Some(n) = parse_leading_u32(v) {
                        if (1..=5).contains(&n) {
                            state.config.passes = n;
                            state.focused_node = Some(sem_id::PASSES);
                            state.status_msg = format!("Pass count set to {}x", n);
                            (SemanticOutcome::Ok, Action::Redraw)
                        } else {
                            (SemanticOutcome::Unsupported, Action::None)
                        }
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::SIZE => match action {
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::SIZE);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Invoke | SemanticAction::Toggle if !state.progress.running => {
                    state.apply_click(Hit::SizeBtn);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Adjust(delta) if !state.progress.running => {
                    if let Some(n) =
                        parse_adjust_delta(delta, state.config.size_mib as i32, 1, 1, 16)
                    {
                        state.config.size_mib = n as u32;
                        state.focused_node = Some(sem_id::SIZE);
                        state.status_msg = format!("Test file size set to {} MiB", n);
                        (SemanticOutcome::Ok, Action::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                SemanticAction::SetValue(v) if !state.progress.running => {
                    if let Some(n) = parse_leading_u32(v) {
                        if (1..=16).contains(&n) {
                            state.config.size_mib = n;
                            state.focused_node = Some(sem_id::SIZE);
                            state.status_msg = format!("Test file size set to {} MiB", n);
                            (SemanticOutcome::Ok, Action::Redraw)
                        } else {
                            (SemanticOutcome::Unsupported, Action::None)
                        }
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::PATTERN => match action {
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::PATTERN);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Invoke | SemanticAction::Toggle if !state.progress.running => {
                    state.apply_click(Hit::PatternBtn);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::SetValue(v) if !state.progress.running => {
                    if let Some(p) = parse_pattern_input(v) {
                        state.config.pattern = p;
                        state.focused_node = Some(sem_id::PATTERN);
                        state.status_msg = format!("Test pattern set to {}", p.label());
                        (SemanticOutcome::Ok, Action::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::RUN_SEQ1M..=sem_id::RUN_RND64K => {
                let kind = TestKind::ALL[(node_id - sem_id::RUN_SEQ1M) as usize];
                match action {
                    SemanticAction::Invoke => {
                        let act = state.apply_click(Hit::RunSingle(kind));
                        (SemanticOutcome::Ok, act)
                    }
                    SemanticAction::Select | SemanticAction::Focus => {
                        state.focused_node = Some(node_id);
                        if !state.progress.running {
                            state.status_msg = format!(
                                "Focused {} ({})  •  Press Enter to run single test",
                                kind.short_name(),
                                kind.sub_label()
                            );
                        }
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                    _ => (SemanticOutcome::Unsupported, Action::None),
                }
            }
            sem_id::READ_BASE..=sem_id::STORAGE_INDEX => {
                (SemanticOutcome::Unsupported, Action::None)
            }
            _ => (SemanticOutcome::NotFound, Action::None),
        },
        Tab::Charts => match node_id {
            sem_id::CHARTS_BASELINE => match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    if state.history.is_empty() {
                        (SemanticOutcome::Unsupported, Action::None)
                    } else {
                        state.apply_click(Hit::CycleBaseline);
                        (SemanticOutcome::Ok, Action::Redraw)
                    }
                }
                SemanticAction::Adjust(delta) => {
                    if state.history.is_empty() {
                        (SemanticOutcome::Unsupported, Action::None)
                    } else {
                        let s = delta.trim();
                        if verb_eq(s, "inc") || s.starts_with('+') {
                            state.cycle_baseline();
                            state.focused_node = Some(sem_id::CHARTS_BASELINE);
                            (SemanticOutcome::Ok, Action::Redraw)
                        } else if verb_eq(s, "dec") || s.starts_with('-') {
                            state.cycle_baseline_rev();
                            state.focused_node = Some(sem_id::CHARTS_BASELINE);
                            (SemanticOutcome::Ok, Action::Redraw)
                        } else if let Some(idx) = parse_adjust_delta(
                            s,
                            state.baseline_idx as i32,
                            1,
                            0,
                            (state.history.len() - 1) as i32,
                        ) {
                            state.baseline_idx = idx as usize;
                            let name = state.history[state.baseline_idx].label.clone();
                            state.status_msg = format!("Comparing against '{}'", name);
                            state.focused_node = Some(sem_id::CHARTS_BASELINE);
                            (SemanticOutcome::Ok, Action::Redraw)
                        } else {
                            (SemanticOutcome::Unsupported, Action::None)
                        }
                    }
                }
                SemanticAction::SetValue(v) => {
                    if let Some(idx) = parse_baseline_input(&state.history, v) {
                        state.baseline_idx = idx;
                        state.focused_node = Some(sem_id::CHARTS_BASELINE);
                        let name = state.history[idx].label.clone();
                        state.status_msg = format!("Comparing against '{}'", name);
                        (SemanticOutcome::Ok, Action::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::CHARTS_BASELINE);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::CHARTS_COMPARISON..=sem_id::CHARTS_TIERS => {
                (SemanticOutcome::Unsupported, Action::None)
            }
            _ => (SemanticOutcome::NotFound, Action::None),
        },
        Tab::History => match node_id {
            sem_id::HIST_LOAD => match action {
                SemanticAction::Invoke if !state.history.is_empty() => {
                    state.load_selected_history();
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_LOAD);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_BASE => match action {
                SemanticAction::Invoke if !state.history.is_empty() => {
                    state.focused_node = Some(sem_id::HIST_BASE);
                    state.set_selected_as_baseline();
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_BASE);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_DEL => match action {
                SemanticAction::Invoke if state.history.len() > 1 => {
                    state.focused_node = Some(sem_id::HIST_DEL);
                    state.delete_selected_history();
                    (SemanticOutcome::Ok, Action::PersistHistory)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_DEL);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_EXPORT => match action {
                SemanticAction::Invoke if !state.history.is_empty() => {
                    state.focused_node = Some(sem_id::HIST_EXPORT);
                    (SemanticOutcome::Ok, Action::ExportReport)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_EXPORT);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_PRESETS => match action {
                SemanticAction::Invoke => {
                    state.focused_node = Some(sem_id::HIST_PRESETS);
                    state.reset_starters();
                    (SemanticOutcome::Ok, Action::PersistHistory)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_PRESETS);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_FILTER => match action {
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus_history_filter();
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::SetValue(text) => {
                    state.set_history_filter(text);
                    state.focused_node = Some(sem_id::HIST_FILTER);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_SCROLL_UP => match action {
                SemanticAction::Invoke if state.history_scroll > 0 => {
                    state.history_scroll -= 1;
                    state.focused_node = Some(sem_id::HIST_SCROLL_UP);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_SCROLL_UP);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_SCROLL_DOWN => match action {
                SemanticAction::Invoke if state.can_scroll_history_down() => {
                    state.history_scroll += 1;
                    state.focused_node = Some(sem_id::HIST_SCROLL_DOWN);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_SCROLL_DOWN);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            sem_id::HIST_LIST => match action {
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    if apply_history_scroll(state, arg) {
                        state.focused_node = Some(sem_id::HIST_LIST);
                        (SemanticOutcome::Ok, Action::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, Action::None)
                    }
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(sem_id::HIST_LIST);
                    (SemanticOutcome::Ok, Action::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, Action::None),
            },
            id if (sem_id::HIST_ROW_BASE..sem_id::HIST_ROW_BASE + VISIBLE_HISTORY_ROWS as u32)
                .contains(&id) =>
            {
                let vis = (id - sem_id::HIST_ROW_BASE) as usize;
                let filtered = state.filtered_history_indices();
                let pos = state.history_scroll + vis;
                if let Some(&orig_idx) = filtered.get(pos) {
                    match action {
                        SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                            state.selected_history = orig_idx;
                            state.focused_node = Some(id);
                            state.status_msg = format!(
                                "Selected '{}' ({} pts, {})",
                                state.history[orig_idx].label,
                                format_u64_commas(state.history[orig_idx].composite_score() as u64),
                                state.history[orig_idx].storage_tier()
                            );
                            (SemanticOutcome::Ok, Action::Redraw)
                        }
                        _ => (SemanticOutcome::Unsupported, Action::None),
                    }
                } else {
                    (SemanticOutcome::NotFound, Action::None)
                }
            }
            sem_id::HIST_DETAIL => (SemanticOutcome::Unsupported, Action::None),
            _ => (SemanticOutcome::NotFound, Action::None),
        },
    }
}

/// Convenience wrapper for pure state-level semantic action handling & host tests.
#[allow(dead_code)]
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    handle_semantic_act_with_action(state, node_id, action).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{RunProgress, VolumeInfo, WIN_H, WIN_W};
    use alloc::vec::Vec;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, CAP_COMMAND,
        SCHEMA_JSON_MAX,
    };

    #[test]
    fn semantic_tree_v3_validates_across_all_tabs_and_running_states() {
        let mut st = AppState::new(None, VolumeInfo::fallback());

        // 1. Default Benchmark tab
        let t_bench = build_semantic_tree(&st);
        t_bench.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let ctl = t_bench.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DiskBench Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);
        assert_eq!(t_bench.find(sem_id::PASSES).unwrap().role, Role::Slider);
        assert_eq!(t_bench.find(sem_id::SIZE).unwrap().role, Role::Slider);
        assert!(t_bench.len() >= 26);
        assert!(t_bench
            .find(sem_id::READ_BASE)
            .unwrap()
            .value
            .contains("248.40 MB/s"));
        assert!(t_bench
            .find(sem_id::STORAGE_INDEX)
            .unwrap()
            .value
            .contains("1,825 pts"));
        assert!(t_bench.find(sem_id::STATUS).unwrap().value.contains("Ready"));

        // 2. Running state on Benchmark tab
        st.progress.running = true;
        st.progress.active_test = Some(TestKind::Rnd4K);
        st.progress.is_write = true;
        st.progress.phase_pct = 55;
        st.progress.overall_pct = 42;
        st.progress.detail = String::from("RND4K Write (Pass 1/2) — 55%");
        let t_run = build_semantic_tree(&st);
        t_run.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_run.find(sem_id::RUN_ALL).unwrap().label, "Stop Benchmark");
        assert_ne!(t_run.find(sem_id::RUN_ALL).unwrap().states & ST_BUSY, 0);
        assert!(t_run
            .find(sem_id::WRITE_BASE + 2)
            .unwrap()
            .value
            .contains("55%"));
        st.progress = RunProgress::default();

        // 3. Charts tab (MB/s & Latency modes)
        st.switch_tab(Tab::Charts);
        let t_charts = build_semantic_tree(&st);
        t_charts.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_charts
            .find(sem_id::CHARTS_COMPARISON)
            .unwrap()
            .value
            .contains("SEQ1M"));
        assert!(t_charts
            .find(sem_id::CHARTS_TIERS)
            .unwrap()
            .value
            .contains("Rank #"));

        st.config.unit = DisplayUnit::LatencyUs;
        let t_charts_lat = build_semantic_tree(&st);
        t_charts_lat.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t_charts_lat
            .find(sem_id::CHARTS_TIERS)
            .unwrap()
            .label
            .contains("RND4K"));

        // 4. History tab (unfiltered and filtered, with ScrollArea parent links)
        st.switch_tab(Tab::History);
        let t_hist = build_semantic_tree(&st);
        t_hist.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_hist.find(sem_id::HIST_LIST).unwrap().role, Role::ScrollArea);
        assert_eq!(
            t_hist.find(sem_id::HIST_ROW_BASE).unwrap().parent_id,
            sem_id::HIST_LIST
        );
        assert!(t_hist
            .find(sem_id::HIST_DETAIL)
            .unwrap()
            .value
            .contains("VirtIO Baseline"));

        st.set_history_filter("nvme");
        let t_hist_filt = build_semantic_tree(&st);
        t_hist_filt.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t_hist_filt.find(sem_id::HIST_FILTER).unwrap().value, "nvme");
        assert!(t_hist_filt
            .find(sem_id::HIST_ROW_BASE)
            .unwrap()
            .label
            .contains("NVMe"));
        assert!(t_hist_filt.find(sem_id::HIST_ROW_BASE + 1).is_none());
    }

    #[test]
    fn semantic_act_handles_all_8_variants_and_not_found() {
        let mut st = AppState::new(None, VolumeInfo::fallback());

        // Unknown ID must return NotFound
        assert_eq!(
            handle_semantic_act(&mut st, 999_999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Inactive tab node (History Load while on Benchmark tab) must return NotFound
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::HIST_LOAD, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        // Read-only Status label returns Unsupported
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );

        // Toggle / SetValue / Adjust on Passes, Size, Pattern
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::PASSES, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.passes, 3);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::PASSES, SemanticAction::Adjust("+2")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.passes, 5);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::SIZE, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.size_mib, 2);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::SIZE, SemanticAction::SetValue("8 MiB")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.size_mib, 8);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::PATTERN, SemanticAction::SetValue("zero")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.pattern, DataPattern::ZeroFill);

        // Select Unit IOPS
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::UNIT_IOPS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.unit, DisplayUnit::Iops);

        // Focus a single test row & invoke RunAll -> StartAll action
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::RUN_RND4K, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_eq!(st.focused_node, Some(sem_id::RUN_RND4K));
        let (out, act) =
            handle_semantic_act_with_action(&mut st, sem_id::RUN_ALL, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, Action::StartAll);

        // Switch to Charts & Adjust + SetValue baseline
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::TAB_CHARTS, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Charts);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::CHARTS_BASELINE, SemanticAction::Adjust("inc")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::CHARTS_BASELINE, SemanticAction::SetValue("nvme")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.baseline_idx, 2);

        // Switch to History, populate enough runs to scroll, test Scroll action on HIST_LIST
        for i in 0..10 {
            let mut r = BenchmarkRun::empty_live(0, format!("2026-12-31 00:00:{i:02}"), st.config);
            r.results[0].read = IoMetric::from_preset(20_000, 1024 * 1024);
            st.record_real_run(r);
        }
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::TAB_HISTORY, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::HIST_LIST, SemanticAction::Scroll("down")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.history_scroll, 1);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::HIST_LIST, SemanticAction::Scroll("top")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.history_scroll, 0);

        // SetValue on Filter textbox, Select row, Invoke Load
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::HIST_FILTER, SemanticAction::SetValue("SATA")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filtered_history_len(), 1);
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::HIST_ROW_BASE, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(st.history[st.selected_history].label, "SATA III SSD Ref");
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::HIST_LOAD, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Benchmark);
        assert_eq!(st.active_run.label, "SATA III SSD Ref");
    }

    #[test]
    fn nid_app_ctl_commands_and_set_value_fallback_cover_all_features() {
        let mut st = AppState::new(None, VolumeInfo::fallback());

        // Tab + SetValue fallback
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("tab charts")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Charts);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::SetValue("tab benchmark")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.tab, Tab::Benchmark);

        // Config commands
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("passes 4")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.passes, 4);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("size 8")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.size_mib, 8);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("pattern mixed")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.pattern, DataPattern::Mixed);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("unit latency")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.config.unit, DisplayUnit::LatencyUs);

        // Run & Stop & Export & Volume Refresh
        let (out_all, act_all) = handle_semantic_act_with_action(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("run all"),
        );
        assert_eq!((out_all, act_all), (SemanticOutcome::Ok, Action::StartAll));

        let (out_r4, act_r4) = handle_semantic_act_with_action(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("run rnd4k"),
        );
        assert_eq!(
            (out_r4, act_r4),
            (SemanticOutcome::Ok, Action::StartSingle(TestKind::Rnd4K))
        );

        st.progress.running = true;
        let (out_stop, act_stop) = handle_semantic_act_with_action(
            &mut st,
            NID_APP_CTL,
            SemanticAction::Command("stop"),
        );
        assert_eq!((out_stop, act_stop), (SemanticOutcome::Ok, Action::StopBench));
        st.progress.running = false;

        assert_eq!(
            handle_semantic_act_with_action(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("volume.refresh")
            ),
            (SemanticOutcome::Ok, Action::RefreshVolume)
        );
        assert_eq!(
            handle_semantic_act_with_action(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("export")
            ),
            (SemanticOutcome::Ok, Action::ExportReport)
        );

        // Baseline & History commands
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("baseline nvme")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.baseline_idx, 2);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("history.filter sata")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filtered_history_len(), 1);
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("history.filter")),
            SemanticOutcome::Ok
        );
        assert_eq!(st.filtered_history_len(), 3);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("history.select 2")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.selected_history, 1);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("history.baseline 1")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.baseline_idx, 0);
        assert_eq!(
            handle_semantic_act(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("history.load 3")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(st.active_run.label, "NVMe Gen3 Ref");
        assert_eq!(
            handle_semantic_act_with_action(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("history.delete")
            ),
            (SemanticOutcome::Ok, Action::PersistHistory)
        );
        assert_eq!(
            handle_semantic_act_with_action(
                &mut st,
                NID_APP_CTL,
                SemanticAction::Command("history.presets")
            ),
            (SemanticOutcome::Ok, Action::PersistHistory)
        );

        // Scroll, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("scroll top")),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("help")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("volume.refresh"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("schema")),
            SemanticOutcome::Ok
        );
        assert!(st.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command("status")),
            SemanticOutcome::Ok
        );

        // Invalid commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_cmd",
            "tab bogus",
            "run bogus",
            "passes 99",
            "size 99",
            "pattern bogus",
            "unit bogus",
            "baseline nonexistent_drive",
            "history.select 999",
            "scroll sideways",
        ] {
            assert_eq!(
                handle_semantic_act(&mut st, NID_APP_CTL, SemanticAction::Command(bad)),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut st = AppState::new(None, VolumeInfo::fallback());
        assert!(!st.sem_log.is_empty());
        assert_eq!(st.sem_log.entries()[0].verb, "app.start");

        let pre_tree = build_semantic_tree(&st);
        let mut log = core::mem::replace(&mut st.sem_log, SemanticLogger::new("diskbench"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            9,
            Some(SemanticAction::SetValue("unit iops")),
            &mut log,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut st, nid, act),
        );
        let domain = core::mem::replace(&mut st.sem_log, log);
        merge_semantic_log(&mut st.sem_log, &domain);

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.config.unit, DisplayUnit::Iops);
        assert!(st
            .sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Cmd && e.verb == "command"));

        assert_logger_bounded_and_redacted(&mut st.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let st = AppState::new(None, VolumeInfo::fallback());
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"diskbench\""));
        for cmd in COMMANDS {
            assert!(
                json.contains(&format!("\"verb\":\"{}\"", cmd.verb)),
                "missing command verb {}",
                cmd.verb
            );
        }
        let disk = include_str!("../semantic.schema.json").trim();
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&default_state)"
        );
    }

    #[test]
    fn semantic_interactive_labels_are_unique_and_fingerprint_tracks_state() {
        let mut st = AppState::new(None, VolumeInfo::fallback());
        for tab in Tab::ALL {
            st.switch_tab(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            let mut seen_labels: Vec<&str> = Vec::new();
            for n in tree.nodes() {
                if (n.states & ST_INTERACTIVE) != 0 {
                    assert!(
                        !seen_labels.contains(&n.label.as_str()),
                        "duplicate interactive label '{}' on tab {:?}",
                        n.label,
                        tab
                    );
                    seen_labels.push(n.label.as_str());
                }
            }
        }

        st.switch_tab(Tab::Benchmark);
        let fp1 = build_semantic_tree(&st).fingerprint();
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::UNIT_IOPS, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let fp2 = build_semantic_tree(&st).fingerprint();
        assert_ne!(fp1, fp2);
    }
}
