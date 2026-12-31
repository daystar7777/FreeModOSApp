//! OS-Native Semantic Control v3 tree builder, declarative command catalog, schema generator,
//! and direct `OP_SEMANTIC_ACT` dispatcher for DiffMerge Studio.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;

use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

use crate::engine::{now_ms, DiffMergeApp, FocusArea, Preset, ViewMode};
use crate::layout;

/// Stable, globally unique non-zero semantic node IDs for DiffMerge Studio.
/// (`NID_APP_CTL = 1` is reserved by `app_semantic`.)
pub mod node_id {
    // 10..19: Main toolbar tabs, hunk navigation, merge actions, options & file I/O
    pub const TAB_SIDE_BY_SIDE: u32 = 10;
    pub const TAB_UNIFIED: u32 = 11;
    pub const BTN_PREV_HUNK: u32 = 12;
    pub const BTN_NEXT_HUNK: u32 = 13;
    pub const BTN_COPY_L2R: u32 = 14;
    pub const BTN_COPY_R2L: u32 = 15;
    pub const BTN_SWAP: u32 = 16;
    pub const CHK_IGNORE_WS: u32 = 17;
    pub const BTN_LOAD_HOME: u32 = 18;
    pub const BTN_SAVE_RIGHT: u32 = 19;

    // 20..29: Presets & undo
    pub const PRESET_RUST: u32 = 20;
    pub const PRESET_CONFIG: u32 = 21;
    pub const PRESET_HOME: u32 = 22;
    pub const BTN_UNDO: u32 = 23;

    // 30..39: Summary badges & viewport scroll container
    pub const SUMMARY_BAR: u32 = 30;
    pub const DIFF_VIEWPORT: u32 = 39;

    // 40..49: Diff document views (children of DIFF_VIEWPORT), minimap slider, hunk list container
    pub const DOC_LEFT: u32 = 40;
    pub const DOC_RIGHT: u32 = 41;
    pub const DOC_UNIFIED: u32 = 42;
    pub const MINIMAP_SLIDER: u32 = 44;
    pub const HUNK_LIST: u32 = 49;

    // 50..59: Hunk navigator strip items (children of HUNK_LIST, visible slots 0..5) + empty banner
    pub const HUNK_ITEM_BASE: u32 = 50; // 50..54
    pub const HUNK_IDENTICAL_LABEL: u32 = 59;

    // 70: Status bar
    pub const STATUS_BAR: u32 = 70;
}

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "view",
        args: "<side|unified|toggle>",
        summary: "Switch Side-by-Side or Unified Patch view",
    },
    CommandSpec {
        verb: "preset",
        args: "<rust|config|home>",
        summary: "Load comparison preset or /home samples",
    },
    CommandSpec {
        verb: "hunk.next",
        args: "",
        summary: "Select next diff hunk",
    },
    CommandSpec {
        verb: "hunk.prev",
        args: "",
        summary: "Select previous diff hunk",
    },
    CommandSpec {
        verb: "hunk.select",
        args: "<1..N>",
        summary: "Select diff hunk by 1-based index",
    },
    CommandSpec {
        verb: "merge.l2r",
        args: "[1..N|all]",
        summary: "Merge active, indexed, or all hunks Left -> Right",
    },
    CommandSpec {
        verb: "merge.r2l",
        args: "[1..N|all]",
        summary: "Merge active, indexed, or all hunks Right -> Left",
    },
    CommandSpec {
        verb: "swap",
        args: "",
        summary: "Swap left and right files",
    },
    CommandSpec {
        verb: "ignore_ws",
        args: "<on|off|toggle>",
        summary: "Toggle ignore whitespace mode",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last merge or swap",
    },
    CommandSpec {
        verb: "load",
        args: "[home] | left=<PATH> right=<PATH>",
        summary: "Load /home samples or two file paths",
    },
    CommandSpec {
        verb: "set_text",
        args: "side=<left|right> text=<TEXT> [name=<NAME>]",
        summary: "Replace left or right diff buffer text",
    },
    CommandSpec {
        verb: "save",
        args: "[path=<PATH>]",
        summary: "Save merged right-side buffer to disk",
    },
    CommandSpec {
        verb: "copy_patch",
        args: "",
        summary: "Copy unified diff patch to clipboard",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|pageup|pagedown|top|bottom|left|right|+N|-N|=N>",
        summary: "Scroll diff viewport vertically or horizontally",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status bar",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh full diff and hunk status summary",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemanticActEffects {
    pub outcome: SemanticOutcome,
    pub load_home: bool,
    pub load_paths: Option<(String, String)>,
    pub save_merged: bool,
    pub save_path: Option<String>,
    pub copy_patch: bool,
}

impl SemanticActEffects {
    const fn ok() -> Self {
        Self {
            outcome: SemanticOutcome::Ok,
            load_home: false,
            load_paths: None,
            save_merged: false,
            save_path: None,
            copy_patch: false,
        }
    }

    const fn unsupported() -> Self {
        Self {
            outcome: SemanticOutcome::Unsupported,
            load_home: false,
            load_paths: None,
            save_merged: false,
            save_path: None,
            copy_patch: false,
        }
    }

    const fn not_found() -> Self {
        Self {
            outcome: SemanticOutcome::NotFound,
            load_home: false,
            load_paths: None,
            save_merged: false,
            save_path: None,
            copy_patch: false,
        }
    }
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for DiffMerge Studio.
pub fn schema_json(app: &DiffMergeApp) -> String {
    let tree = build_semantic_tree(app);
    format_schema_json("diffmerge", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain entries captured in a temporary `SemanticLogger` back into `dst`
/// (used when bridging `dispatch_semantic_act_logged` with `DiffMergeApp.sem_log`).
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

/// Build the deterministic window-local Semantic v3 tree matching exact rects painted by `ui.rs`.
pub fn build_semantic_tree(app: &DiffMergeApp) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let has_hunks = !app.diff.hunks.is_empty();

    // ---- 0. Root Command/Action Controller (`NID_APP_CTL = 1`) ----
    let ctl_summary = app.status_summary();
    tree.app_control(layout::app_control_rect(), "DiffMerge Control", &ctl_summary);

    // ---- Row 1: Main Toolbar ----
    tree.tab(
        node_id::TAB_SIDE_BY_SIDE,
        layout::tab_side_by_side_rect(),
        "Side-by-Side",
        app.view_mode == ViewMode::SideBySide,
        app.focus == FocusArea::Toolbar && app.view_mode == ViewMode::SideBySide,
    );
    tree.tab(
        node_id::TAB_UNIFIED,
        layout::tab_unified_rect(),
        "Unified Patch",
        app.view_mode == ViewMode::UnifiedPatch,
        app.focus == FocusArea::Toolbar && app.view_mode == ViewMode::UnifiedPatch,
    );
    tree.button(
        node_id::BTN_PREV_HUNK,
        layout::btn_prev_hunk_rect(),
        "Prev Hunk",
        has_hunks,
        false,
    );
    tree.button(
        node_id::BTN_NEXT_HUNK,
        layout::btn_next_hunk_rect(),
        "Next Hunk",
        has_hunks,
        false,
    );
    tree.button(
        node_id::BTN_COPY_L2R,
        layout::btn_copy_l2r_rect(),
        "Copy L->R (Merge Left to Right)",
        app.active_hunk.is_some(),
        false,
    );
    tree.button(
        node_id::BTN_COPY_R2L,
        layout::btn_copy_r2l_rect(),
        "Copy R->L (Merge Right to Left)",
        app.active_hunk.is_some(),
        false,
    );
    tree.button(
        node_id::BTN_SWAP,
        layout::btn_swap_rect(),
        "Swap Sides",
        true,
        false,
    );
    tree.checkbox(
        node_id::CHK_IGNORE_WS,
        layout::chk_ignore_ws_rect(),
        "Ignore Whitespace",
        app.ignore_whitespace,
        true,
    );
    tree.button(
        node_id::BTN_LOAD_HOME,
        layout::btn_load_home_rect(),
        "Load /home",
        true,
        false,
    );
    tree.button(
        node_id::BTN_SAVE_RIGHT,
        layout::btn_save_right_rect(),
        "Save Right (Save Merged)",
        true,
        false,
    );

    // ---- Row 2: Presets, Undo & Summary Bar ----
    tree.button(
        node_id::PRESET_RUST,
        layout::preset_rust_rect(),
        "Preset: Rust Refactor",
        true,
        app.active_preset == Preset::RustRefactor,
    );
    tree.button(
        node_id::PRESET_CONFIG,
        layout::preset_config_rect(),
        "Preset: Config Diff",
        true,
        app.active_preset == Preset::ConfigDiff,
    );
    tree.button(
        node_id::PRESET_HOME,
        layout::preset_home_rect(),
        "Preset: /home Samples",
        true,
        app.active_preset == Preset::HomeSamples,
    );
    tree.button(
        node_id::BTN_UNDO,
        layout::btn_undo_rect(),
        "Undo",
        app.can_undo(),
        false,
    );

    let summary_val = format!(
        "+{} -{} ~{} ={} | {}",
        app.diff.stats.added,
        app.diff.stats.removed,
        app.diff.stats.changed,
        app.diff.stats.equal,
        app.active_hunk_badge_text(),
    );
    tree.label_val(
        node_id::SUMMARY_BAR,
        layout::summary_group_rect(),
        "Diff Summary",
        &summary_val,
    );

    // ---- Main Diff Viewport (`Role::ScrollArea`) + Child Documents + Minimap Slider ----
    let vp_val = format!(
        "row {}/{} col {} | {} rows",
        app.scroll_row,
        app.max_scroll(),
        app.hscroll_chars,
        app.total_rows()
    );
    tree.scrollarea(
        node_id::DIFF_VIEWPORT,
        layout::diff_panel_rect(),
        "Diff Viewport",
        &vp_val,
    );

    match app.view_mode {
        ViewMode::SideBySide => {
            let left_val = format!(
                "{} lines | {}",
                app.left_lines.len(),
                preview_doc_line(
                    &app.left_lines,
                    app.active_hunk
                        .and_then(|i| app.diff.hunks.get(i).map(|h| h.left_start))
                )
            );
            let right_val = format!(
                "{} lines | {}",
                app.right_lines.len(),
                preview_doc_line(
                    &app.right_lines,
                    app.active_hunk
                        .and_then(|i| app.diff.hunks.get(i).map(|h| h.right_start))
                )
            );
            let mut st_l = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL;
            if app.focus == FocusArea::LeftPane {
                st_l |= ST_FOCUSED;
            }
            tree.push_child(
                node_id::DOC_LEFT,
                node_id::DIFF_VIEWPORT,
                Role::Document,
                st_l,
                layout::left_doc_rect(),
                &format!("Left: {}", app.left_name),
                &left_val,
            );
            let mut st_r = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL;
            if app.focus == FocusArea::RightPane {
                st_r |= ST_FOCUSED;
            }
            tree.push_child(
                node_id::DOC_RIGHT,
                node_id::DIFF_VIEWPORT,
                Role::Document,
                st_r,
                layout::right_doc_rect(),
                &format!("Right: {}", app.right_name),
                &right_val,
            );
        }
        ViewMode::UnifiedPatch => {
            let patch_preview = app
                .diff
                .unified_rows
                .iter()
                .skip(app.scroll_row)
                .take(2)
                .map(|r| r.text.as_str())
                .collect::<alloc::vec::Vec<_>>()
                .join(" | ");
            let uni_val = format!(
                "{} hunks, {} rows | {}",
                app.diff.hunks.len(),
                app.diff.unified_rows.len(),
                patch_preview
            );
            let mut st_u = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL;
            if app.focus == FocusArea::UnifiedPane {
                st_u |= ST_FOCUSED;
            }
            tree.push_child(
                node_id::DOC_UNIFIED,
                node_id::DIFF_VIEWPORT,
                Role::Document,
                st_u,
                layout::unified_doc_rect(),
                &format!("Unified Patch: {} -> {}", app.left_name, app.right_name),
                &uni_val,
            );
        }
    }

    let minimap_val = format!("row {}/{}", app.scroll_row, app.max_scroll());
    tree.slider(
        node_id::MINIMAP_SLIDER,
        layout::minimap_rect(),
        "Diff Minimap",
        &minimap_val,
        app.max_scroll() > 0,
        false,
    );

    // ---- Bottom Hunk Navigator Strip (`Role::ScrollArea` + child items) ----
    tree.scrollarea(
        node_id::HUNK_LIST,
        layout::hunk_bar_rect(),
        "Hunk Navigator",
        &app.active_hunk_badge_text(),
    );
    if app.diff.hunks.is_empty() {
        tree.push_child(
            node_id::HUNK_IDENTICAL_LABEL,
            node_id::HUNK_LIST,
            Role::Label,
            ST_VISIBLE,
            layout::hunk_identical_banner_rect(),
            "Diff Hunks",
            "No differences — files are identical",
        );
    } else {
        let (h_start, h_end) = app.visible_hunk_window();
        for (slot, hunk_idx) in (h_start..h_end).enumerate() {
            if let Some(hunk) = app.diff.hunks.get(hunk_idx) {
                tree.list_item_in(
                    node_id::HUNK_ITEM_BASE + slot as u32,
                    node_id::HUNK_LIST,
                    layout::hunk_card_rect(slot),
                    &format!("Hunk {}", hunk.label),
                    &hunk.summary,
                    app.active_hunk == Some(hunk_idx),
                );
            }
        }
    }

    // ---- Status Bar ----
    tree.label_val(
        node_id::STATUS_BAR,
        layout::statusbar_rect(),
        "Status",
        &app.status_msg,
    );

    tree
}

fn preview_doc_line(lines: &[String], focus_line: Option<usize>) -> String {
    if lines.is_empty() {
        return String::from("(empty)");
    }
    let idx = focus_line.unwrap_or(0).min(lines.len() - 1);
    let trimmed = lines[idx].trim();
    if trimmed.is_empty() {
        format!("L{}: (blank)", idx + 1)
    } else {
        format!("L{}: {}", idx + 1, trimmed)
    }
}

fn apply_scroll_arg(app: &mut DiffMergeApp, raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return false;
    }
    if verb_eq(s, "up") {
        app.scroll_by(-3);
        return true;
    }
    if verb_eq(s, "down") {
        app.scroll_by(3);
        return true;
    }
    if verb_eq(s, "pageup") || verb_eq(s, "page_up") || verb_eq(s, "pgup") {
        app.scroll_by(-12);
        return true;
    }
    if verb_eq(s, "pagedown") || verb_eq(s, "page_down") || verb_eq(s, "pgdn") {
        app.scroll_by(12);
        return true;
    }
    if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
        app.scroll_home();
        return true;
    }
    if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
        app.scroll_end();
        return true;
    }
    if verb_eq(s, "left") {
        app.hscroll_by(-8);
        return true;
    }
    if verb_eq(s, "right") {
        app.hscroll_by(8);
        return true;
    }
    if let Some(col_str) = parse_kv_arg(s, "col") {
        if let Ok(col) = col_str.parse::<usize>() {
            app.set_hscroll(col);
            return true;
        }
        return false;
    }
    let max_s = app.max_scroll() as i32;
    if let Some(next_row) = parse_adjust_delta(s, app.scroll_row as i32, 3, 0, max_s) {
        app.scroll_to_row(next_row.max(0) as usize);
        return true;
    }
    false
}

fn parse_bool_toggle(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || verb_eq(s, "toggle") {
        Some(!current)
    } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
        Some(true)
    } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
        Some(false)
    } else {
        None
    }
}

fn unescape_inline_newlines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn handle_app_command(app: &mut DiffMergeApp, raw: &str) -> SemanticActEffects {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticActEffects::unsupported();
    }
    let ts = now_ms();

    if verb_eq(verb, "view") {
        let ok = if verb_eq(args, "side") || verb_eq(args, "sbs") || verb_eq(args, "side-by-side") {
            app.set_view_mode(ViewMode::SideBySide);
            true
        } else if verb_eq(args, "unified") || verb_eq(args, "patch") {
            app.set_view_mode(ViewMode::UnifiedPatch);
            true
        } else if args.is_empty() || verb_eq(args, "toggle") {
            app.toggle_view_mode();
            true
        } else {
            false
        };
        if ok {
            app.sem_log.log_cmd(ts, LogActor::Agent, 0, "view", "mode", args);
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "preset") {
        if verb_eq(args, "rust") || args == "0" || args == "1" {
            app.load_builtin_preset(Preset::RustRefactor);
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "preset", "rust", &app.status_msg);
            return SemanticActEffects::ok();
        }
        if verb_eq(args, "config") || args == "2" {
            app.load_builtin_preset(Preset::ConfigDiff);
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "preset", "config", &app.status_msg);
            return SemanticActEffects::ok();
        }
        if verb_eq(args, "home") || args == "3" {
            app.load_builtin_preset(Preset::HomeSamples);
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "preset", "home", "request /home");
            return SemanticActEffects {
                outcome: SemanticOutcome::Ok,
                load_home: true,
                load_paths: None,
                save_merged: false,
                save_path: None,
                copy_patch: false,
            };
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "hunk.next") {
        app.next_hunk();
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "hunk.next", "hunk", &app.active_hunk_badge_text());
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "hunk.prev") {
        app.prev_hunk();
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "hunk.prev", "hunk", &app.active_hunk_badge_text());
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "hunk.select") {
        let Ok(one_based) = args.trim().parse::<usize>() else {
            return SemanticActEffects::unsupported();
        };
        if one_based == 0 || one_based > app.diff.hunks.len() {
            return SemanticActEffects::unsupported();
        }
        app.select_hunk(one_based - 1);
        app.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "hunk.select",
            "hunk",
            &app.active_hunk_badge_text(),
        );
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "merge.l2r") {
        let a = args.trim();
        let ok = if a.is_empty() {
            app.merge_active_left_to_right();
            true
        } else if verb_eq(a, "all") {
            app.merge_all_left_to_right();
            true
        } else if let Ok(n) = a.parse::<usize>() {
            if n >= 1 && n <= app.diff.hunks.len() {
                app.merge_hunk_left_to_right(n - 1);
                true
            } else {
                false
            }
        } else {
            false
        };
        if ok {
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "merge.l2r", "merge", &app.status_msg);
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "merge.r2l") {
        let a = args.trim();
        let ok = if a.is_empty() {
            app.merge_active_right_to_left();
            true
        } else if verb_eq(a, "all") {
            app.merge_all_right_to_left();
            true
        } else if let Ok(n) = a.parse::<usize>() {
            if n >= 1 && n <= app.diff.hunks.len() {
                app.merge_hunk_right_to_left(n - 1);
                true
            } else {
                false
            }
        } else {
            false
        };
        if ok {
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "merge.r2l", "merge", &app.status_msg);
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "swap") {
        app.swap_sides();
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "swap", "sides", &app.status_msg);
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "ignore_ws") {
        let Some(val) = parse_bool_toggle(args, app.ignore_whitespace) else {
            return SemanticActEffects::unsupported();
        };
        app.set_ignore_whitespace(val);
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "ignore_ws", "option", &app.status_msg);
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "undo") {
        app.undo();
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "undo", "history", &app.status_msg);
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "load") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "home") {
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "load", "/home", "sample pair");
            return SemanticActEffects {
                outcome: SemanticOutcome::Ok,
                load_home: true,
                load_paths: None,
                save_merged: false,
                save_path: None,
                copy_patch: false,
            };
        }
        let left_p = parse_kv_arg(a, "left");
        let right_p = parse_kv_arg(a, "right");
        if let (Some(lp), Some(rp)) = (left_p, right_p) {
            if !lp.is_empty() && !rp.is_empty() {
                app.status_msg = format!("Requested load {} vs {}", lp, rp);
                app.sem_log
                    .log_cmd(ts, LogActor::Agent, 0, "load", lp, rp);
                return SemanticActEffects {
                    outcome: SemanticOutcome::Ok,
                    load_home: false,
                    load_paths: Some((String::from(lp), String::from(rp))),
                    save_merged: false,
                    save_path: None,
                    copy_patch: false,
                };
            }
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "set_text") {
        let Some(side) = parse_kv_arg(args, "side") else {
            return SemanticActEffects::unsupported();
        };
        let Some(text_raw) = parse_kv_arg(args, "text") else {
            return SemanticActEffects::unsupported();
        };
        let is_left = if verb_eq(side, "left") {
            true
        } else if verb_eq(side, "right") {
            false
        } else {
            return SemanticActEffects::unsupported();
        };
        let name = parse_kv_arg(args, "name");
        let text = unescape_inline_newlines(text_raw);
        app.set_side_text(is_left, name, &text);
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "set_text", side, &app.status_msg);
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "save") {
        let custom_path = parse_kv_arg(args, "path")
            .filter(|p| !p.is_empty())
            .map(String::from);
        if !args.trim().is_empty() && custom_path.is_none() {
            return SemanticActEffects::unsupported();
        }
        let target_label = custom_path
            .as_deref()
            .unwrap_or("/home/.appdata/diffmerge/merged.txt");
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "save", target_label, "save merged");
        return SemanticActEffects {
            outcome: SemanticOutcome::Ok,
            load_home: false,
            load_paths: None,
            save_merged: true,
            save_path: custom_path,
            copy_patch: false,
        };
    }

    if verb_eq(verb, "copy_patch") {
        let patch = app.unified_patch_text();
        app.status_msg = if patch.is_empty() {
            String::from("No diff patch to copy (files identical)")
        } else {
            format!("Prepared unified patch ({} bytes) for clipboard", patch.len())
        };
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "copy_patch", "clipboard", &app.status_msg);
        return SemanticActEffects {
            outcome: SemanticOutcome::Ok,
            load_home: false,
            load_paths: None,
            save_merged: false,
            save_path: None,
            copy_patch: true,
        };
    }

    if verb_eq(verb, "scroll") {
        if apply_scroll_arg(app, args) {
            app.status_msg = format!(
                "Scrolled to row {}/{} col {}",
                app.scroll_row,
                app.max_scroll(),
                app.hscroll_chars
            );
            app.sem_log
                .log_cmd(ts, LogActor::Agent, 0, "scroll", "viewport", &app.status_msg);
            return SemanticActEffects::ok();
        }
        return SemanticActEffects::unsupported();
    }

    if verb_eq(verb, "help") {
        app.status_msg = String::from(
            "Commands: view, preset, hunk.next/prev/select, merge.l2r/r2l, swap, ignore_ws, undo, load, set_text, save, copy_patch, scroll, schema, status",
        );
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "help", "diffmerge", "listed commands");
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(app);
        app.status_msg = format!(
            "Schema v3: {} cmds, {}B json",
            COMMANDS.len(),
            js.len()
        );
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "schema", "diffmerge", &app.status_msg);
        return SemanticActEffects::ok();
    }

    if verb_eq(verb, "status") {
        app.status_msg = app.status_summary();
        app.sem_log
            .log_cmd(ts, LogActor::Agent, 0, "status", "diffmerge", &app.status_msg);
        return SemanticActEffects::ok();
    }

    SemanticActEffects::unsupported()
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) against `DiffMergeApp`.
pub fn handle_semantic_act(
    app: &mut DiffMergeApp,
    nid: u32,
    action: SemanticAction<'_>,
) -> SemanticActEffects {
    match nid {
        NID_APP_CTL => match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                handle_app_command(app, raw)
            }
            SemanticAction::Scroll(arg) => {
                if apply_scroll_arg(app, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::TAB_SIDE_BY_SIDE => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.set_view_mode(ViewMode::SideBySide);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::TAB_UNIFIED => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.set_view_mode(ViewMode::UnifiedPatch);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_PREV_HUNK => match action {
            SemanticAction::Invoke => {
                app.prev_hunk();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_NEXT_HUNK => match action {
            SemanticAction::Invoke => {
                app.next_hunk();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_COPY_L2R => match action {
            SemanticAction::Invoke => {
                app.merge_active_left_to_right();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_COPY_R2L => match action {
            SemanticAction::Invoke => {
                app.merge_active_right_to_left();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_SWAP => match action {
            SemanticAction::Invoke => {
                app.swap_sides();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::CHK_IGNORE_WS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                app.toggle_ignore_whitespace();
                SemanticActEffects::ok()
            }
            SemanticAction::SetValue(v) => {
                if let Some(enabled) = parse_bool_toggle(v, app.ignore_whitespace) {
                    app.set_ignore_whitespace(enabled);
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_LOAD_HOME => match action {
            SemanticAction::Invoke => SemanticActEffects {
                outcome: SemanticOutcome::Ok,
                load_home: true,
                load_paths: None,
                save_merged: false,
                save_path: None,
                copy_patch: false,
            },
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_SAVE_RIGHT => match action {
            SemanticAction::Invoke => SemanticActEffects {
                outcome: SemanticOutcome::Ok,
                load_home: false,
                load_paths: None,
                save_merged: true,
                save_path: None,
                copy_patch: false,
            },
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::PRESET_RUST => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.load_builtin_preset(Preset::RustRefactor);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::PRESET_CONFIG => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.load_builtin_preset(Preset::ConfigDiff);
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::PRESET_HOME => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                app.load_builtin_preset(Preset::HomeSamples);
                SemanticActEffects {
                    outcome: SemanticOutcome::Ok,
                    load_home: true,
                    load_paths: None,
                    save_merged: false,
                    save_path: None,
                    copy_patch: false,
                }
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::BTN_UNDO => match action {
            SemanticAction::Invoke => {
                app.undo();
                SemanticActEffects::ok()
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::Toolbar;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::DIFF_VIEWPORT => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                if apply_scroll_arg(app, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => {
                app.focus = match app.view_mode {
                    ViewMode::SideBySide => FocusArea::LeftPane,
                    ViewMode::UnifiedPatch => FocusArea::UnifiedPane,
                };
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::MINIMAP_SLIDER => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) | SemanticAction::Scroll(arg) => {
                if apply_scroll_arg(app, arg) {
                    SemanticActEffects::ok()
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::LeftPane;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        node_id::DOC_LEFT => {
            if app.view_mode != ViewMode::SideBySide {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    app.focus = FocusArea::LeftPane;
                    SemanticActEffects::ok()
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    if apply_scroll_arg(app, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
                }
                SemanticAction::SetValue(text) => {
                    let expanded = unescape_inline_newlines(text);
                    app.set_side_text(true, None, &expanded);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        node_id::DOC_RIGHT => {
            if app.view_mode != ViewMode::SideBySide {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    app.focus = FocusArea::RightPane;
                    SemanticActEffects::ok()
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    if apply_scroll_arg(app, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
                }
                SemanticAction::SetValue(text) => {
                    let expanded = unescape_inline_newlines(text);
                    app.set_side_text(false, None, &expanded);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        node_id::DOC_UNIFIED => {
            if app.view_mode != ViewMode::UnifiedPatch {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Focus | SemanticAction::Select => {
                    app.focus = FocusArea::UnifiedPane;
                    SemanticActEffects::ok()
                }
                SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                    if apply_scroll_arg(app, arg) {
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        node_id::HUNK_LIST => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "next") || verb_eq(s, "down") || verb_eq(s, "right") || verb_eq(s, "inc") {
                    app.next_hunk();
                    SemanticActEffects::ok()
                } else if verb_eq(s, "prev") || verb_eq(s, "up") || verb_eq(s, "left") || verb_eq(s, "dec") {
                    app.prev_hunk();
                    SemanticActEffects::ok()
                } else if verb_eq(s, "top") || verb_eq(s, "home") || verb_eq(s, "min") {
                    if !app.diff.hunks.is_empty() {
                        app.select_hunk(0);
                    }
                    SemanticActEffects::ok()
                } else if verb_eq(s, "bottom") || verb_eq(s, "end") || verb_eq(s, "max") {
                    if !app.diff.hunks.is_empty() {
                        app.select_hunk(app.diff.hunks.len() - 1);
                    }
                    SemanticActEffects::ok()
                } else if let Some(cur) = app.active_hunk {
                    let max_h = app.diff.hunks.len().saturating_sub(1) as i32;
                    if let Some(next) = parse_adjust_delta(s, cur as i32, 1, 0, max_h) {
                        app.select_hunk(next.max(0) as usize);
                        SemanticActEffects::ok()
                    } else {
                        SemanticActEffects::unsupported()
                    }
                } else {
                    SemanticActEffects::unsupported()
                }
            }
            SemanticAction::Focus => {
                app.focus = FocusArea::HunkStrip;
                SemanticActEffects::ok()
            }
            _ => SemanticActEffects::unsupported(),
        },
        nid if (node_id::HUNK_ITEM_BASE
            ..node_id::HUNK_ITEM_BASE + layout::MAX_VISIBLE_HUNK_CARDS as u32)
            .contains(&nid) =>
        {
            let slot = (nid - node_id::HUNK_ITEM_BASE) as usize;
            let (h_start, h_end) = app.visible_hunk_window();
            let target_hunk = h_start + slot;
            if target_hunk >= h_end {
                return SemanticActEffects::not_found();
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    app.focus = FocusArea::HunkStrip;
                    app.select_hunk(target_hunk);
                    SemanticActEffects::ok()
                }
                _ => SemanticActEffects::unsupported(),
            }
        }
        node_id::SUMMARY_BAR | node_id::STATUS_BAR => SemanticActEffects::unsupported(),
        node_id::HUNK_IDENTICAL_LABEL if app.diff.hunks.is_empty() => {
            SemanticActEffects::unsupported()
        }
        _ => SemanticActEffects::not_found(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, CAP_COMMAND,
        CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED, ST_FOCUSED, ST_SECRET, ST_SELECTED,
    };

    #[test]
    fn semantic_tree_v3_valid_across_view_modes_and_identical_state() {
        let mut app = DiffMergeApp::new();
        let tree_sbs = build_semantic_tree(&app);
        tree_sbs.assert_valid_v3(layout::WIDTH as i32, layout::HEIGHT as i32);

        let ctl = tree_sbs.find(NID_APP_CTL).expect("NID_APP_CTL missing");
        assert_eq!(ctl.role, Role::Command);
        assert_eq!(ctl.label, "DiffMerge Control");
        assert_ne!(ctl.states & CAP_COMMAND, 0);
        assert_ne!(ctl.states & CAP_SET_VALUE, 0);

        assert!(tree_sbs.find(node_id::DIFF_VIEWPORT).is_some());
        assert_eq!(
            tree_sbs.find(node_id::DOC_LEFT).unwrap().parent_id,
            node_id::DIFF_VIEWPORT
        );
        assert_eq!(
            tree_sbs.find(node_id::DOC_RIGHT).unwrap().parent_id,
            node_id::DIFF_VIEWPORT
        );
        assert!(tree_sbs.find(node_id::DOC_UNIFIED).is_none());
        assert_eq!(
            tree_sbs.find(node_id::MINIMAP_SLIDER).unwrap().role,
            Role::Slider
        );
        assert_eq!(
            tree_sbs.find(node_id::HUNK_LIST).unwrap().role,
            Role::ScrollArea
        );
        assert_eq!(
            tree_sbs.find(node_id::HUNK_ITEM_BASE).unwrap().parent_id,
            node_id::HUNK_LIST
        );
        assert!(tree_sbs.find(node_id::STATUS_BAR).is_some());

        // Zero secret leaks
        for node in tree_sbs.nodes() {
            assert_eq!(node.states & ST_SECRET, 0);
        }

        // Switch to Unified Patch
        app.set_view_mode(ViewMode::UnifiedPatch);
        let tree_uni = build_semantic_tree(&app);
        tree_uni.assert_valid_v3(layout::WIDTH as i32, layout::HEIGHT as i32);
        assert_eq!(
            tree_uni.find(node_id::DOC_UNIFIED).unwrap().parent_id,
            node_id::DIFF_VIEWPORT
        );
        assert!(tree_uni.find(node_id::DOC_LEFT).is_none());
        assert_ne!(tree_sbs.fingerprint(), tree_uni.fingerprint());

        // Resolve all hunks -> identical banner child node valid
        while !app.diff.hunks.is_empty() {
            app.merge_active_left_to_right();
        }
        let tree_eq = build_semantic_tree(&app);
        tree_eq.assert_valid_v3(layout::WIDTH as i32, layout::HEIGHT as i32);
        assert_eq!(
            tree_eq.find(node_id::HUNK_IDENTICAL_LABEL).unwrap().parent_id,
            node_id::HUNK_LIST
        );
        assert!(tree_eq.find(node_id::HUNK_ITEM_BASE).is_none());
    }

    #[test]
    fn semantic_actions_drive_tabs_checkbox_navigation_merge_scroll_adjust_and_io() {
        let mut app = DiffMergeApp::new();

        // Select Unified Patch tab
        let r_uni = handle_semantic_act(&mut app, node_id::TAB_UNIFIED, SemanticAction::Select);
        assert_eq!(r_uni.outcome, SemanticOutcome::Ok);
        assert_eq!(app.view_mode, ViewMode::UnifiedPatch);

        // Inactive Side-by-Side doc returns NotFound while in Unified mode
        let r_stale = handle_semantic_act(&mut app, node_id::DOC_LEFT, SemanticAction::Focus);
        assert_eq!(r_stale.outcome, SemanticOutcome::NotFound);

        // Focus & Scroll Unified doc
        let r_foc = handle_semantic_act(&mut app, node_id::DOC_UNIFIED, SemanticAction::Focus);
        assert_eq!(r_foc.outcome, SemanticOutcome::Ok);
        let t_uni = build_semantic_tree(&app);
        assert_ne!(
            t_uni.find(node_id::DOC_UNIFIED).unwrap().states & ST_FOCUSED,
            0
        );
        let r_scr = handle_semantic_act(
            &mut app,
            node_id::DOC_UNIFIED,
            SemanticAction::Scroll("down"),
        );
        assert_eq!(r_scr.outcome, SemanticOutcome::Ok);

        // Adjust & SetValue on Minimap slider
        let r_adj = handle_semantic_act(
            &mut app,
            node_id::MINIMAP_SLIDER,
            SemanticAction::Adjust("+4"),
        );
        assert_eq!(r_adj.outcome, SemanticOutcome::Ok);
        let r_top = handle_semantic_act(
            &mut app,
            node_id::MINIMAP_SLIDER,
            SemanticAction::Adjust("min"),
        );
        assert_eq!(r_top.outcome, SemanticOutcome::Ok);
        assert_eq!(app.scroll_row, 0);

        // Scroll on Hunk List container steps active hunk
        let r_hnext = handle_semantic_act(
            &mut app,
            node_id::HUNK_LIST,
            SemanticAction::Scroll("next"),
        );
        assert_eq!(r_hnext.outcome, SemanticOutcome::Ok);
        assert_eq!(app.active_hunk, Some(1));

        // Toggle Ignore Whitespace checkbox
        let hunks_before = app.diff.hunks.len();
        let r_ws = handle_semantic_act(&mut app, node_id::CHK_IGNORE_WS, SemanticAction::Toggle);
        assert_eq!(r_ws.outcome, SemanticOutcome::Ok);
        assert!(app.ignore_whitespace);
        assert!(app.diff.hunks.len() < hunks_before);
        let t_ws = build_semantic_tree(&app);
        assert_ne!(
            t_ws.find(node_id::CHK_IGNORE_WS).unwrap().states & ST_CHECKED,
            0
        );

        // Select hunk list item & merge Left -> Right
        let r_item = handle_semantic_act(&mut app, node_id::HUNK_ITEM_BASE, SemanticAction::Select);
        assert_eq!(r_item.outcome, SemanticOutcome::Ok);
        assert_eq!(app.active_hunk, Some(0));
        let t_sel = build_semantic_tree(&app);
        assert_ne!(
            t_sel.find(node_id::HUNK_ITEM_BASE).unwrap().states & ST_SELECTED,
            0
        );

        let h_before_merge = app.diff.hunks.len();
        let r_merge = handle_semantic_act(&mut app, node_id::BTN_COPY_L2R, SemanticAction::Invoke);
        assert_eq!(r_merge.outcome, SemanticOutcome::Ok);
        assert_eq!(app.diff.hunks.len(), h_before_merge - 1);

        // Save Right & Load /home propagate I/O effects cleanly
        let r_save = handle_semantic_act(&mut app, node_id::BTN_SAVE_RIGHT, SemanticAction::Invoke);
        assert_eq!(r_save.outcome, SemanticOutcome::Ok);
        assert!(r_save.save_merged);

        let r_load = handle_semantic_act(&mut app, node_id::BTN_LOAD_HOME, SemanticAction::Invoke);
        assert_eq!(r_load.outcome, SemanticOutcome::Ok);
        assert!(r_load.load_home);
    }

    #[test]
    fn nid_app_ctl_commands_and_set_value_fallback_cover_all_features() {
        let mut app = DiffMergeApp::new();

        // View & preset commands
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("view unified"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.view_mode, ViewMode::UnifiedPatch);
        // SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::SetValue("view side"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.view_mode, ViewMode::SideBySide);

        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("preset config"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.active_preset, Preset::ConfigDiff);

        // Hunk navigation + selection
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("hunk.select 2"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.active_hunk, Some(1));
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("hunk.next"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.active_hunk, Some(2));
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("hunk.prev"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.active_hunk, Some(1));

        // Merge + undo + swap + ignore_ws
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("merge.l2r all"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert!(app.diff.hunks.is_empty());
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("undo")).outcome,
            SemanticOutcome::Ok
        );
        assert!(!app.diff.hunks.is_empty());
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("merge.r2l 1"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("swap")).outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("ignore_ws on"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert!(app.ignore_whitespace);

        // set_text + DOC_RIGHT SetValue
        assert_eq!(
            handle_semantic_act(
                &mut app,
                NID_APP_CTL,
                SemanticAction::Command("set_text side=left name=a.txt text=\"alpha\\nbeta\"")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.left_name, "a.txt");
        assert_eq!(app.left_lines.len(), 2);
        assert_eq!(
            handle_semantic_act(
                &mut app,
                node_id::DOC_RIGHT,
                SemanticAction::SetValue("alpha\\ngamma")
            )
            .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(app.diff.hunks.len(), 1);

        // File I/O + clipboard commands
        let eff_load = handle_semantic_act(
            &mut app,
            NID_APP_CTL,
            SemanticAction::Command("load left=/home/a.txt right=/home/b.txt"),
        );
        assert_eq!(eff_load.outcome, SemanticOutcome::Ok);
        assert_eq!(
            eff_load.load_paths,
            Some((String::from("/home/a.txt"), String::from("/home/b.txt")))
        );

        let eff_save = handle_semantic_act(
            &mut app,
            NID_APP_CTL,
            SemanticAction::Command("save path=/home/out.txt"),
        );
        assert_eq!(eff_save.outcome, SemanticOutcome::Ok);
        assert!(eff_save.save_merged);
        assert_eq!(eff_save.save_path, Some(String::from("/home/out.txt")));

        let eff_patch = handle_semantic_act(
            &mut app,
            NID_APP_CTL,
            SemanticAction::Command("copy_patch"),
        );
        assert_eq!(eff_patch.outcome, SemanticOutcome::Ok);
        assert!(eff_patch.copy_patch);

        // Scroll, help, schema, status
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("scroll bottom"))
                .outcome,
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("help")).outcome,
            SemanticOutcome::Ok
        );
        assert!(app.status_msg.contains("merge.l2r"));
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("schema")).outcome,
            SemanticOutcome::Ok
        );
        assert!(app.status_msg.contains("Schema v3"));
        assert_eq!(
            handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command("status")).outcome,
            SemanticOutcome::Ok
        );

        // Invalid commands return Unsupported cleanly
        for bad in [
            "",
            "bogus_cmd",
            "view 3d",
            "preset unknown",
            "hunk.select 0",
            "hunk.select 999",
            "merge.l2r 999",
            "ignore_ws maybe",
            "load left=/only",
            "set_text side=mid text=hi",
            "scroll sideways",
        ] {
            assert_eq!(
                handle_semantic_act(&mut app, NID_APP_CTL, SemanticAction::Command(bad)).outcome,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&app).assert_valid_v3(layout::WIDTH as i32, layout::HEIGHT as i32);
    }

    #[test]
    fn semantic_logger_bounded_redacted_and_dispatch_logged() {
        let mut app = DiffMergeApp::new();
        assert!(!app.sem_log.is_empty());
        assert_eq!(app.sem_log.entries()[0].verb, "app.start");

        let pre_tree = build_semantic_tree(&app);
        let mut log = core::mem::replace(&mut app.sem_log, SemanticLogger::new("diffmerge"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("preset config")),
            &mut log,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut app, nid, act).outcome,
        );
        let domain = core::mem::replace(&mut app.sem_log, log);
        merge_semantic_log(&mut app.sem_log, &domain);

        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(app.active_preset, Preset::ConfigDiff);
        assert!(app
            .sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Cmd && e.verb == "command"));

        assert_logger_bounded_and_redacted(&mut app.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_synced_with_checked_in_file() {
        let app = DiffMergeApp::new();
        let json = schema_json(&app);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"diffmerge\""));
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
            "checked-in semantic.schema.json must match schema_json(&DiffMergeApp::new())"
        );
    }

    #[test]
    fn alt_f4_helper_detects_clean_exit_combo() {
        assert!(app_semantic::is_alt_f4(
            app_semantic::VK_F4,
            app_semantic::MOD_ALT_BIT
        ));
        assert!(!app_semantic::is_alt_f4(app_semantic::VK_F4, 0));
        assert!(!app_semantic::is_alt_f4(0x1B, app_semantic::MOD_ALT_BIT));
    }
}
