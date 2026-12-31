//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog,
//! declarative JSON schema generator, and `OP_SEMANTIC_ACT` router for TreeMap Disk Analyzer.
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

#![cfg_attr(not(target_os = "none"), allow(dead_code))]

use crate::engine::{
    layout, AppAction, AppState, ExportFormat, SortMode, ViewTab, VISIBLE_EXT_ROWS_FULL,
    VISIBLE_EXT_ROWS_SPLIT, VISIBLE_LARGEST_ROWS, VISIBLE_TREE_ROWS,
};
use crate::scanner::{format_bytes, format_pct, format_permille};
use alloc::{format, string::String, vec::Vec};
#[cfg(test)]
use app_semantic::{dispatch_action_logged, SemanticLogger};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec,
    Role, SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL,
    CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};

pub mod sem_id {
    pub use app_semantic::NID_APP_CTL;

    // Toolbar buttons
    pub const BTN_RESCAN: u32 = 10;
    pub const BTN_UP: u32 = 11;
    pub const BTN_RESET: u32 = 12;
    pub const BTN_DRILL: u32 = 13;

    // View tabs
    pub const TAB_TREEMAP: u32 = 20;
    pub const TAB_LARGEST: u32 = 21;
    pub const TAB_EXTENSIONS: u32 = 22;

    // Checkboxes
    pub const CHK_LABELS: u32 = 30;
    pub const CHK_CUSHION: u32 = 31;

    // Scrollable list containers & interactive cushion treemap canvas
    pub const LIST_TREE: u32 = 40;
    pub const LIST_EXT: u32 = 41;
    pub const LIST_LARGEST: u32 = 42;
    pub const PANEL_TREEMAP: u32 = 50;

    // Breadcrumb & status bar
    pub const LABEL_ROOT: u32 = 60;
    pub const LABEL_STATUS: u32 = 61;

    // Dynamic visible row ID ranges (children of LIST_TREE / LIST_EXT / LIST_LARGEST)
    pub const TREE_ROW_BASE: u32 = 100; // 100..107
    pub const EXT_ROW_BASE: u32 = 200; // 200..214
    pub const LARGEST_ROW_BASE: u32 = 300; // 300..315
}

/// Complete declarative Semantic Control v3 command catalog for TreeMap (`NID_APP_CTL`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "scan", args: "", summary: "Rescan /home disk usage tree" },
    CommandSpec { verb: "tab", args: "<treemap|largest|extensions>", summary: "Switch active analyzer view tab" },
    CommandSpec { verb: "select", args: "<path|name|idx>", summary: "Select file or folder node" },
    CommandSpec { verb: "drill", args: "[path|name|idx]", summary: "Drill down into selected or named folder" },
    CommandSpec { verb: "up", args: "", summary: "Navigate up to parent directory" },
    CommandSpec { verb: "reset", args: "", summary: "Reset treemap root to /home" },
    CommandSpec { verb: "expand", args: "[path|name]", summary: "Expand folder in directory tree" },
    CommandSpec { verb: "collapse", args: "[path|name]", summary: "Collapse folder in directory tree" },
    CommandSpec { verb: "sort", args: "<size_desc|size_asc|name|files>", summary: "Sort directories, files, and extensions" },
    CommandSpec { verb: "filter.ext", args: "<.ext|clear>", summary: "Highlight or clear file extension filter" },
    CommandSpec { verb: "filter.min_size", args: "<bytes|0>", summary: "Filter largest files by minimum size" },
    CommandSpec { verb: "filter.search", args: "<query|clear>", summary: "Filter largest files by name/path" },
    CommandSpec { verb: "filter.clear", args: "", summary: "Clear all active extension/size/search filters" },
    CommandSpec { verb: "zoom", args: "<in|out|reset|1..6>", summary: "Drill zoom or set treemap nesting depth" },
    CommandSpec { verb: "depth", args: "<1..6|+1|-1|inc|dec>", summary: "Adjust cushion treemap nesting depth" },
    CommandSpec { verb: "labels", args: "<on|off|toggle>", summary: "Toggle treemap tile labels" },
    CommandSpec { verb: "cushion", args: "<on|off|toggle>", summary: "Toggle 3D cushion shading" },
    CommandSpec { verb: "scroll", args: "[tree|ext|largest] <up|down|top|bottom>", summary: "Scroll visible list pane" },
    CommandSpec { verb: "export", args: "<json|csv|text>", summary: "Export disk usage report for active root" },
    CommandSpec { verb: "find", args: "<query>", summary: "Find and select matching node in tree" },
    CommandSpec { verb: "help", args: "", summary: "List available commands in status bar" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema stats" },
    CommandSpec { verb: "status", args: "", summary: "Refresh root, filter, and log summary" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for TreeMap.
pub fn schema_json(state: &AppState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("treemap", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Build the complete bounded Semantic Control v3 `SemanticTree` representing the current window state.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut t = SemanticTree::new();

    let root = state.tree.get(state.root_id).unwrap_or_else(|| state.tree.root());
    let root_total = root.total_size;

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    let ctl_summary = format!(
        "tab={} root={} {} {}f sort={} d={}",
        state.view.slug(),
        root.path,
        format_bytes(root_total),
        root.file_count,
        state.sort_mode.as_str(),
        state.max_depth
    );
    t.app_control(layout::APP_CTL, "TreeMap Control", &ctl_summary);

    // Top toolbar buttons
    t.button(sem_id::BTN_RESCAN, layout::BTN_RESCAN, "Rescan /home", true, false);
    t.button(sem_id::BTN_UP, layout::BTN_UP, "Up Folder", state.can_go_up(), false);
    t.button(sem_id::BTN_RESET, layout::BTN_RESET, "Reset Root", state.can_go_up(), false);
    t.button(sem_id::BTN_DRILL, layout::BTN_DRILL, "Drill Down", state.can_drill_down(), false);

    // View tabs
    t.tab(
        sem_id::TAB_TREEMAP,
        layout::TAB_TREEMAP,
        ViewTab::TreemapTree.label(),
        state.view == ViewTab::TreemapTree,
        state.focused_node == Some(sem_id::TAB_TREEMAP),
    );
    t.tab(
        sem_id::TAB_LARGEST,
        layout::TAB_LARGEST,
        ViewTab::LargestFiles.label(),
        state.view == ViewTab::LargestFiles,
        state.focused_node == Some(sem_id::TAB_LARGEST),
    );
    t.tab(
        sem_id::TAB_EXTENSIONS,
        layout::TAB_EXTENSIONS,
        ViewTab::Extensions.label(),
        state.view == ViewTab::Extensions,
        state.focused_node == Some(sem_id::TAB_EXTENSIONS),
    );

    // Checkboxes
    t.checkbox(sem_id::CHK_LABELS, layout::CHK_LABELS, "Show Labels", state.show_labels, true);
    t.checkbox(
        sem_id::CHK_CUSHION,
        layout::CHK_CUSHION,
        "Cushion Shading",
        state.show_cushion,
        true,
    );

    // Breadcrumb root summary
    t.label_val(
        sem_id::LABEL_ROOT,
        layout::BREADCRUMB_TEXT,
        "Active Root",
        &state.root_summary(),
    );

    match state.view {
        ViewTab::TreemapTree => {
            // Directory / File Tree ScrollArea + hierarchical child items
            t.scrollarea(
                sem_id::LIST_TREE,
                layout::TREE_PANEL,
                "Directory Tree",
                &format!(
                    "{} items (scroll {})",
                    state.tree_rows.len(),
                    state.tree_scroll
                ),
            );
            for vis in 0..VISIBLE_TREE_ROWS {
                let idx = state.tree_scroll + vis;
                let Some(row) = state.tree_rows.get(idx) else {
                    break;
                };
                let Some(node) = state.tree.get(row.node_id) else {
                    continue;
                };
                let label = if node.is_dir {
                    format!("{}/", node.name)
                } else {
                    node.name.clone()
                };
                let val = format!(
                    "{} ({})",
                    format_bytes(node.total_size),
                    format_pct(node.total_size, root_total)
                );
                t.list_item_in(
                    sem_id::TREE_ROW_BASE + vis as u32,
                    sem_id::LIST_TREE,
                    layout::tree_row_rect(vis),
                    &label,
                    &val,
                    state.selected_id == row.node_id,
                );
            }

            // Extensions legend ScrollArea + hierarchical child items
            t.scrollarea(
                sem_id::LIST_EXT,
                layout::EXT_PANEL,
                "File Extensions",
                &format!("{} types (scroll {})", state.ext_stats.len(), state.ext_scroll),
            );
            for vis in 0..VISIBLE_EXT_ROWS_SPLIT {
                let idx = state.ext_scroll + vis;
                let Some(stat) = state.ext_stats.get(idx) else {
                    break;
                };
                let val = format!(
                    "{} files, {} ({})",
                    stat.file_count,
                    format_bytes(stat.total_size),
                    format_permille(stat.permille, stat.total_size > 0)
                );
                let selected = state.ext_filter.as_deref() == Some(stat.ext.as_str());
                t.list_item_in(
                    sem_id::EXT_ROW_BASE + vis as u32,
                    sem_id::LIST_EXT,
                    layout::ext_split_row_rect(vis),
                    &stat.ext,
                    &val,
                    selected,
                );
            }

            // Interactive 3D Cushion Treemap Canvas (`Role::Canvas`, `CAP_COMMAND | CAP_SCROLL | CAP_ADJUST | CAP_SET_VALUE`)
            let tm_summary = format!(
                "{} | {} tiles | {} | d={} | Cushion:{} Labels:{}",
                root.path,
                state.treemap.tiles.len(),
                format_bytes(root_total),
                state.max_depth,
                if state.show_cushion { "On" } else { "Off" },
                if state.show_labels { "On" } else { "Off" }
            );
            let mut canvas_st = ST_VISIBLE
                | ST_ENABLED
                | ST_INTERACTIVE
                | CAP_COMMAND
                | CAP_SCROLL
                | CAP_ADJUST
                | CAP_SET_VALUE;
            if state.focused_node == Some(sem_id::PANEL_TREEMAP) {
                canvas_st |= ST_FOCUSED;
            }
            t.push(
                sem_id::PANEL_TREEMAP,
                Role::Canvas,
                canvas_st,
                layout::TREEMAP_PANEL,
                "Cushion Treemap",
                &tm_summary,
            );
        }
        ViewTab::LargestFiles => {
            t.scrollarea(
                sem_id::LIST_LARGEST,
                layout::LARGEST_PANEL,
                "Largest Files",
                &format!(
                    "Top {} files (scroll {})",
                    state.largest_files.len(),
                    state.largest_scroll
                ),
            );
            for vis in 0..VISIBLE_LARGEST_ROWS {
                let idx = state.largest_scroll + vis;
                let Some(&nid) = state.largest_files.get(idx) else {
                    break;
                };
                let Some(node) = state.tree.get(nid) else {
                    continue;
                };
                let label = format!("#{} {}", idx + 1, node.name);
                let val = format!(
                    "{} ({}) {}",
                    format_bytes(node.own_size),
                    format_pct(node.own_size, root_total),
                    node.path
                );
                t.list_item_in(
                    sem_id::LARGEST_ROW_BASE + vis as u32,
                    sem_id::LIST_LARGEST,
                    layout::largest_row_rect(vis),
                    &label,
                    &val,
                    state.selected_id == nid,
                );
            }
        }
        ViewTab::Extensions => {
            t.scrollarea(
                sem_id::LIST_EXT,
                layout::EXT_FULL_PANEL,
                "Extensions Breakdown",
                &format!("{} file types (scroll {})", state.ext_stats.len(), state.ext_scroll),
            );
            for vis in 0..VISIBLE_EXT_ROWS_FULL {
                let idx = state.ext_scroll + vis;
                let Some(stat) = state.ext_stats.get(idx) else {
                    break;
                };
                let val = format!(
                    "{} | {} files | {} ({})",
                    stat.description,
                    stat.file_count,
                    format_bytes(stat.total_size),
                    format_permille(stat.permille, stat.total_size > 0)
                );
                let selected = state.ext_filter.as_deref() == Some(stat.ext.as_str());
                t.list_item_in(
                    sem_id::EXT_ROW_BASE + vis as u32,
                    sem_id::LIST_EXT,
                    layout::ext_full_row_rect(vis),
                    &stat.ext,
                    &val,
                    selected,
                );
            }
        }
    }

    // Status bar
    t.label_val(
        sem_id::LABEL_STATUS,
        layout::STATUS_BAR,
        "Status Bar",
        &state.status_primary(),
    );

    t
}

fn parse_toggle_arg(cur: bool, arg: &str) -> Option<bool> {
    let t = arg.trim();
    if t.is_empty() || verb_eq(t, "toggle") {
        Some(!cur)
    } else if verb_eq(t, "on") || verb_eq(t, "true") || t == "1" {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || t == "0" {
        Some(false)
    } else {
        None
    }
}

fn resolve_target_node(state: &AppState, arg: &str) -> Option<usize> {
    let t = arg.trim();
    if t.is_empty() {
        return Some(state.selected_id);
    }
    if let Ok(row_idx) = t.parse::<usize>() {
        return match state.view {
            ViewTab::TreemapTree => state.tree_rows.get(row_idx).map(|r| r.node_id),
            ViewTab::LargestFiles => state.largest_files.get(row_idx).copied(),
            ViewTab::Extensions => state.tree.nodes.get(row_idx).map(|_| row_idx),
        };
    }
    state.find_node_by_query(t)
}

/// Execute a Semantic Control v3 command against `AppState`.
pub fn execute_command(state: &mut AppState, raw: &str) -> (SemanticOutcome, AppAction) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "scan") || verb_eq(verb, "rescan") {
        return (SemanticOutcome::Ok, AppAction::Rescan);
    }

    if verb_eq(verb, "tab") {
        let t = parse_kv_arg(args, "view").unwrap_or(args).trim();
        let tab = if verb_eq(t, "treemap") || verb_eq(t, "tree") || t == "0" || t == "1" {
            ViewTab::TreemapTree
        } else if verb_eq(t, "largest") || verb_eq(t, "files") || t == "2" {
            ViewTab::LargestFiles
        } else if verb_eq(t, "extensions") || verb_eq(t, "ext") || t == "3" {
            ViewTab::Extensions
        } else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        state.set_view(tab);
        state.status_override = Some(format!("Switched to {} view", tab.label()));
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "select") || verb_eq(verb, "find") {
        let q = parse_kv_arg(args, "path")
            .or_else(|| parse_kv_arg(args, "q"))
            .unwrap_or(args)
            .trim();
        if q.is_empty() {
            return (SemanticOutcome::Unsupported, AppAction::None);
        }
        let Some(nid) = resolve_target_node(state, q) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        state.select_node(nid, true);
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "drill") {
        let target = if args.is_empty() {
            state.selected_id
        } else {
            let q = parse_kv_arg(args, "path").unwrap_or(args);
            match resolve_target_node(state, q) {
                Some(id) => id,
                None => return (SemanticOutcome::Unsupported, AppAction::None),
            }
        };
        if state.drill_down(target) {
            state.set_view(ViewTab::TreemapTree);
            return (SemanticOutcome::Ok, AppAction::Redraw);
        }
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "up") {
        return if state.up_folder() {
            (SemanticOutcome::Ok, AppAction::Redraw)
        } else {
            (SemanticOutcome::Unsupported, AppAction::None)
        };
    }

    if verb_eq(verb, "reset") {
        if state.reset_root() || state.root_id == 0 {
            state.status_override = Some(String::from("Root at /home"));
            return (SemanticOutcome::Ok, AppAction::Redraw);
        }
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "expand") {
        let Some(nid) = resolve_target_node(state, args) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        if let Some(node) = state.tree.get(nid) {
            if node.is_dir && !node.children.is_empty() && nid < state.expanded.len() {
                state.expanded[nid] = true;
                state.rebuild_tree_rows();
                state.select_node(nid, true);
                return (SemanticOutcome::Ok, AppAction::Redraw);
            }
        }
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "collapse") {
        let Some(nid) = resolve_target_node(state, args) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        if nid != state.root_id {
            if let Some(node) = state.tree.get(nid) {
                if node.is_dir && !node.children.is_empty() && nid < state.expanded.len() {
                    state.expanded[nid] = false;
                    state.rebuild_tree_rows();
                    state.select_node(nid, true);
                    return (SemanticOutcome::Ok, AppAction::Redraw);
                }
            }
        }
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "sort") {
        let mode_str = parse_kv_arg(args, "by").unwrap_or(args).trim();
        let Some(mode) = SortMode::parse(mode_str) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        state.set_sort_mode(mode);
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "filter.ext") {
        let ext = parse_kv_arg(args, "ext").unwrap_or(args).trim();
        if ext.is_empty() || verb_eq(ext, "clear") || verb_eq(ext, "none") || ext == "*" {
            state.ext_filter = None;
            state.rebuild_derived();
            state.status_override = Some(String::from("Cleared extension filter"));
            return (SemanticOutcome::Ok, AppAction::Redraw);
        }
        let normalized = if ext.starts_with('.') || ext == "(no ext)" {
            String::from(ext)
        } else {
            format!(".{ext}")
        };
        state.ext_filter = Some(normalized.clone());
        state.rebuild_derived();
        state.status_override = Some(format!("Filtering extension {normalized}"));
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "filter.min_size") {
        let raw_b = parse_kv_arg(args, "bytes").unwrap_or(args).trim();
        let Ok(bytes) = raw_b.parse::<u64>() else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        state.set_min_size_filter(bytes);
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "filter.search") {
        let q = parse_kv_arg(args, "q").unwrap_or(args).trim();
        if q.is_empty() || verb_eq(q, "clear") {
            state.set_search_filter("");
        } else {
            state.set_search_filter(q);
        }
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "filter.clear") {
        state.clear_filters();
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "zoom") {
        let t = args.trim();
        if verb_eq(t, "in") {
            if state.zoom_in() {
                return (SemanticOutcome::Ok, AppAction::Redraw);
            }
            return (SemanticOutcome::Unsupported, AppAction::None);
        }
        if verb_eq(t, "out") {
            if state.zoom_out() {
                return (SemanticOutcome::Ok, AppAction::Redraw);
            }
            return (SemanticOutcome::Unsupported, AppAction::None);
        }
        if verb_eq(t, "reset") {
            let _ = state.reset_root();
            state.set_max_depth(crate::layout_tm::MAX_TREEMAP_DEPTH);
            return (SemanticOutcome::Ok, AppAction::Redraw);
        }
        if let Some(d) = parse_adjust_delta(t, state.max_depth as i32, 1, 1, 6) {
            state.set_max_depth(d as u8);
            return (SemanticOutcome::Ok, AppAction::Redraw);
        }
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "depth") {
        let t = parse_kv_arg(args, "d").unwrap_or(args).trim();
        if let Some(d) = parse_adjust_delta(t, state.max_depth as i32, 1, 1, 6) {
            state.set_max_depth(d as u8);
            return (SemanticOutcome::Ok, AppAction::Redraw);
        }
        return (SemanticOutcome::Unsupported, AppAction::None);
    }

    if verb_eq(verb, "labels") {
        let Some(next) = parse_toggle_arg(state.show_labels, args) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        if state.show_labels != next {
            state.toggle_labels();
        }
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "cushion") {
        let Some(next) = parse_toggle_arg(state.show_cushion, args) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        if state.show_cushion != next {
            state.toggle_cushion();
        }
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "scroll") {
        let (first, rest) = parse_command_line(args);
        let (pane, dir) = if (verb_eq(first, "tree") || verb_eq(first, "ext") || verb_eq(first, "largest"))
            && !rest.is_empty()
        {
            (first, rest)
        } else {
            let default_pane = match state.view {
                ViewTab::TreemapTree => "tree",
                ViewTab::LargestFiles => "largest",
                ViewTab::Extensions => "ext",
            };
            (default_pane, args)
        };
        return if state.scroll_list_pane(pane, dir) {
            (SemanticOutcome::Ok, AppAction::Redraw)
        } else {
            (SemanticOutcome::Unsupported, AppAction::None)
        };
    }

    if verb_eq(verb, "export") {
        let fmt_str = parse_kv_arg(args, "fmt").unwrap_or(args).trim();
        let Some(fmt) = ExportFormat::parse(fmt_str) else {
            return (SemanticOutcome::Unsupported, AppAction::None);
        };
        let payload = state.export_report(fmt);
        state.last_export = format!("{} ({}B)", fmt.path(), payload.len());
        state.status_override = Some(format!(
            "Exported {} report ({} bytes) -> {}",
            fmt.ext(),
            payload.len(),
            fmt.path()
        ));
        return (SemanticOutcome::Ok, AppAction::ExportReport(fmt));
    }

    if verb_eq(verb, "help") {
        let verbs: Vec<&str> = COMMANDS.iter().map(|c| c.verb).collect();
        state.status_override = Some(format!("Commands ({}): {}", COMMANDS.len(), verbs.join(", ")));
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "schema") {
        let s = schema_json(state);
        state.status_override = Some(format!(
            "Schema v3: {} cmds, {} bytes JSON",
            COMMANDS.len(),
            s.len()
        ));
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    if verb_eq(verb, "status") {
        let root = state.tree.get(state.root_id).unwrap_or_else(|| state.tree.root());
        let log_tail = state.sem_log.summary_text();
        state.status_override = Some(format!(
            "tab={} root={} {} {}f sort={} d={} | log: {}",
            state.view.slug(),
            root.path,
            format_bytes(root.total_size),
            root.file_count,
            state.sort_mode.as_str(),
            state.max_depth,
            if log_tail.is_empty() { "idle" } else { log_tail.as_str() }
        ));
        return (SemanticOutcome::Ok, AppAction::Redraw);
    }

    (SemanticOutcome::Unsupported, AppAction::None)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` across all 8 `SemanticAction` variants directly
/// against `AppState`, returning both the semantic protocol outcome and any host/OS action.
pub fn handle_semantic_act(
    state: &mut AppState,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, AppAction) {
    match node_id {
        sem_id::NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd)
            }
            SemanticAction::Invoke => execute_command(state, "status"),
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            SemanticAction::Scroll(dir) => {
                let pane = match state.view {
                    ViewTab::TreemapTree => "tree",
                    ViewTab::LargestFiles => "largest",
                    ViewTab::Extensions => "ext",
                };
                if state.scroll_list_pane(pane, dir) {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Adjust(arg) => {
                if let Some(d) = parse_adjust_delta(arg, state.max_depth as i32, 1, 1, 6) {
                    state.set_max_depth(d as u8);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_RESCAN => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Rescan)
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_UP => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                if state.up_folder() {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_RESET => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                if state.reset_root() {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::BTN_DRILL => match action {
            SemanticAction::Invoke => {
                state.focused_node = Some(node_id);
                if state.drill_down(state.selected_id) {
                    state.set_view(ViewTab::TreemapTree);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::TAB_TREEMAP | sem_id::TAB_LARGEST | sem_id::TAB_EXTENSIONS => {
            let tab = match node_id {
                sem_id::TAB_TREEMAP => ViewTab::TreemapTree,
                sem_id::TAB_LARGEST => ViewTab::LargestFiles,
                _ => ViewTab::Extensions,
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select => {
                    state.focused_node = Some(node_id);
                    state.set_view(tab);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(node_id);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        sem_id::CHK_LABELS => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.focused_node = Some(node_id);
                state.toggle_labels();
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::CHK_CUSHION => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.focused_node = Some(node_id);
                state.toggle_cushion();
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::PANEL_TREEMAP if state.view == ViewTab::TreemapTree => match action {
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                state.focused_node = Some(node_id);
                execute_command(state, cmd)
            }
            SemanticAction::Scroll(dir) => {
                state.focused_node = Some(node_id);
                if verb_eq(dir, "in") {
                    if state.zoom_in() {
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                } else if verb_eq(dir, "out") {
                    if state.zoom_out() {
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                } else if state.scroll_list_pane("tree", dir) {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Adjust(arg) => {
                state.focused_node = Some(node_id);
                if let Some(d) = parse_adjust_delta(arg, state.max_depth as i32, 1, 1, 6) {
                    state.set_max_depth(d as u8);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::LIST_TREE if state.view == ViewTab::TreemapTree => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if state.scroll_list_pane("tree", dir) {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        sem_id::LIST_EXT if matches!(state.view, ViewTab::TreemapTree | ViewTab::Extensions) => {
            match action {
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if state.scroll_list_pane("ext", dir) {
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(node_id);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                _ => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        sem_id::LIST_LARGEST if state.view == ViewTab::LargestFiles => match action {
            SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                if state.scroll_list_pane("largest", dir) {
                    (SemanticOutcome::Ok, AppAction::Redraw)
                } else {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
            SemanticAction::Focus => {
                state.focused_node = Some(node_id);
                (SemanticOutcome::Ok, AppAction::Redraw)
            }
            _ => (SemanticOutcome::Unsupported, AppAction::None),
        },
        id if state.view == ViewTab::TreemapTree
            && id >= sem_id::TREE_ROW_BASE
            && id < sem_id::TREE_ROW_BASE + VISIBLE_TREE_ROWS as u32 =>
        {
            let vis = (id - sem_id::TREE_ROW_BASE) as usize;
            let idx = state.tree_scroll + vis;
            let Some(row) = state.tree_rows.get(idx).copied() else {
                return (SemanticOutcome::NotFound, AppAction::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    state.focused_node = Some(id);
                    state.select_node(row.node_id, false);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Toggle => {
                    state.focused_node = Some(id);
                    state.select_node(row.node_id, false);
                    if row.has_children && row.node_id != state.root_id {
                        let _ = state.toggle_expand(row.node_id);
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                }
                SemanticAction::Invoke => {
                    state.focused_node = Some(id);
                    if row.is_dir && row.node_id != state.root_id {
                        let _ = state.drill_down(row.node_id);
                    } else {
                        state.select_node(row.node_id, false);
                    }
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if state.scroll_list_pane("tree", dir) {
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                }
                SemanticAction::SetValue(_) | SemanticAction::Command(_) => {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
        }
        id if matches!(state.view, ViewTab::TreemapTree | ViewTab::Extensions)
            && id >= sem_id::EXT_ROW_BASE
            && id < sem_id::EXT_ROW_BASE + VISIBLE_EXT_ROWS_FULL as u32 =>
        {
            let max_vis = if state.view == ViewTab::Extensions {
                VISIBLE_EXT_ROWS_FULL
            } else {
                VISIBLE_EXT_ROWS_SPLIT
            };
            let vis = (id - sem_id::EXT_ROW_BASE) as usize;
            if vis >= max_vis {
                return (SemanticOutcome::NotFound, AppAction::None);
            }
            let idx = state.ext_scroll + vis;
            let Some(stat) = state.ext_stats.get(idx) else {
                return (SemanticOutcome::NotFound, AppAction::None);
            };
            let ext = stat.ext.clone();
            match action {
                SemanticAction::Select | SemanticAction::Toggle => {
                    state.focused_node = Some(id);
                    state.toggle_ext_filter(&ext);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Invoke => {
                    state.focused_node = Some(id);
                    if state.view == ViewTab::Extensions {
                        state.ext_filter = Some(ext);
                        state.rebuild_derived();
                        state.set_view(ViewTab::TreemapTree);
                    } else {
                        state.toggle_ext_filter(&ext);
                    }
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Focus => {
                    state.focused_node = Some(id);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if state.scroll_list_pane("ext", dir) {
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                }
                SemanticAction::SetValue(_) | SemanticAction::Command(_) => {
                    (SemanticOutcome::Unsupported, AppAction::None)
                }
            }
        }
        id if state.view == ViewTab::LargestFiles
            && id >= sem_id::LARGEST_ROW_BASE
            && id < sem_id::LARGEST_ROW_BASE + VISIBLE_LARGEST_ROWS as u32 =>
        {
            let vis = (id - sem_id::LARGEST_ROW_BASE) as usize;
            let idx = state.largest_scroll + vis;
            let Some(&nid) = state.largest_files.get(idx) else {
                return (SemanticOutcome::NotFound, AppAction::None);
            };
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    state.focused_node = Some(id);
                    state.select_node(nid, false);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Invoke => {
                    state.focused_node = Some(id);
                    if let Some(parent) = state.tree.get(nid).and_then(|n| n.parent) {
                        if parent != state.root_id {
                            let _ = state.drill_down(parent);
                        }
                    }
                    state.set_view(ViewTab::TreemapTree);
                    state.select_node(nid, true);
                    (SemanticOutcome::Ok, AppAction::Redraw)
                }
                SemanticAction::Scroll(dir) | SemanticAction::Adjust(dir) => {
                    if state.scroll_list_pane("largest", dir) {
                        (SemanticOutcome::Ok, AppAction::Redraw)
                    } else {
                        (SemanticOutcome::Unsupported, AppAction::None)
                    }
                }
                SemanticAction::Toggle
                | SemanticAction::SetValue(_)
                | SemanticAction::Command(_) => (SemanticOutcome::Unsupported, AppAction::None),
            }
        }
        sem_id::LABEL_ROOT | sem_id::LABEL_STATUS => {
            (SemanticOutcome::Unsupported, AppAction::None)
        }
        _ => (SemanticOutcome::NotFound, AppAction::None),
    }
}

/// Host-testable logged semantic dispatch wrapper mirroring the bare-metal event loop.
#[cfg(test)]
pub fn dispatch_logged(
    state: &mut AppState,
    node_id: u32,
    act_id: u32,
    action: Option<SemanticAction<'_>>,
    ts_ms: u64,
) -> (SemanticOutcome, AppAction) {
    state.set_clock_ms(ts_ms);
    let snap = build_semantic_tree(state);
    let mut log_for_dispatch =
        core::mem::replace(&mut state.sem_log, SemanticLogger::new("treemap"));
    let mut pending = AppAction::None;
    let outcome = dispatch_action_logged(
        node_id,
        act_id,
        action,
        &mut log_for_dispatch,
        ts_ms,
        Some(&snap),
        |nid, act| {
            let (out, app_act) = handle_semantic_act(state, nid, act);
            pending = app_act;
            out
        },
    );
    let inner = core::mem::replace(&mut state.sem_log, log_for_dispatch);
    for e in inner.entries() {
        state.sem_log.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { act_id },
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
    (outcome, pending)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{WIN_H, WIN_W};
    use crate::scanner::build_sample_tree;
    use app_semantic::{
        assert_logger_bounded_and_redacted, LogKind, Role, CAP_ADJUST, CAP_COMMAND, CAP_SCROLL,
        CAP_SET_VALUE, SCHEMA_JSON_MAX, ST_CHECKED, ST_ENABLED, ST_SECRET, ST_SELECTED,
    };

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
                    o => Err(format!("unexpected {:?} at {}", o, self.i)),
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
                        o => return Err(format!("expected ',' or '}}' at {}: {:?}", self.i, o)),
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
                        o => return Err(format!("expected ',' or ']' at {}: {:?}", self.i, o)),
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
                let s = self.i;
                while self.i < self.b.len() && self.b[self.i].is_ascii_digit() {
                    self.i += 1;
                }
                if self.i == s {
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
    fn semantic_tree_is_valid_v3_across_all_views_non_overlapping_and_zero_secrets() {
        let mut st = AppState::new(build_sample_tree());
        for tab in ViewTab::ALL {
            st.set_view(tab);
            let tree = build_semantic_tree(&st);
            tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
            if tab == ViewTab::TreemapTree {
                assert_eq!(tree.len(), 29);
                assert_eq!(tree.find(sem_id::PANEL_TREEMAP).unwrap().role, Role::Canvas);
                assert_ne!(
                    tree.find(sem_id::PANEL_TREEMAP).unwrap().states
                        & (CAP_COMMAND | CAP_SCROLL | CAP_ADJUST),
                    0
                );
                assert_eq!(tree.find(sem_id::LIST_TREE).unwrap().role, Role::ScrollArea);
                assert_eq!(
                    tree.find(sem_id::TREE_ROW_BASE).unwrap().parent_id,
                    sem_id::LIST_TREE
                );
                assert_eq!(tree.find(sem_id::LIST_EXT).unwrap().role, Role::ScrollArea);
                assert_eq!(
                    tree.find(sem_id::EXT_ROW_BASE).unwrap().parent_id,
                    sem_id::LIST_EXT
                );
            }
            let ctl = tree.find(sem_id::NID_APP_CTL).unwrap();
            assert_eq!(ctl.role, Role::Command);
            assert_ne!(ctl.states & (CAP_COMMAND | CAP_SET_VALUE), 0);

            // Non-overlapping sibling rects (skipping parent-child pairs)
            let nodes = tree.nodes();
            for i in 0..nodes.len() {
                for j in (i + 1)..nodes.len() {
                    if nodes[i].parent_id == nodes[j].id || nodes[j].parent_id == nodes[i].id {
                        continue;
                    }
                    assert!(
                        nodes[i].rect.intersect(nodes[j].rect).is_empty(),
                        "overlap on {:?} between {} ({:?}) and {} ({:?})",
                        tab,
                        nodes[i].id,
                        nodes[i].rect,
                        nodes[j].id,
                        nodes[j].rect
                    );
                }
            }

            // Zero secret nodes or leaked values
            for n in nodes {
                assert_ne!(n.role, Role::Password);
                assert_eq!(n.states & ST_SECRET, 0);
            }
        }
    }

    #[test]
    fn semantic_act_switches_tabs_and_toggles_checkboxes() {
        let mut st = AppState::new(build_sample_tree());

        // Toggle Show Labels via Toggle
        let (out, act) = handle_semantic_act(&mut st, sem_id::CHK_LABELS, SemanticAction::Toggle);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert!(!st.show_labels);

        // Toggle Cushion Shading via Invoke
        let (out, act) = handle_semantic_act(&mut st, sem_id::CHK_CUSHION, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert!(!st.show_cushion);

        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(tree.find(sem_id::CHK_LABELS).unwrap().states & ST_CHECKED, 0);
        assert_eq!(tree.find(sem_id::CHK_CUSHION).unwrap().states & ST_CHECKED, 0);

        // Switch to Largest Files via Select
        let (out, _) = handle_semantic_act(&mut st, sem_id::TAB_LARGEST, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.view, ViewTab::LargestFiles);

        // Switch to Extensions via Invoke
        let (out, _) = handle_semantic_act(&mut st, sem_id::TAB_EXTENSIONS, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.view, ViewTab::Extensions);
        let ext_tree = build_semantic_tree(&st);
        ext_tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(ext_tree.find(sem_id::TAB_EXTENSIONS).unwrap().states & ST_SELECTED, 0);
    }

    #[test]
    fn semantic_act_tree_drill_down_up_and_reset() {
        let mut st = AppState::new(build_sample_tree());
        // Up Folder is disabled at root
        let tree0 = build_semantic_tree(&st);
        assert_eq!(tree0.find(sem_id::BTN_UP).unwrap().states & ST_ENABLED, 0);

        // Find first directory row below root (index 1) and Invoke to drill down
        assert!(st.tree_rows.len() > 1);
        let dir_row_id = sem_id::TREE_ROW_BASE + 1;
        let target_dir = st.tree_rows[1].node_id;
        assert!(st.tree.get(target_dir).unwrap().is_dir);

        let (out, act) = handle_semantic_act(&mut st, dir_row_id, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert_eq!(st.root_id, target_dir);

        let tree1 = build_semantic_tree(&st);
        tree1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(tree1.find(sem_id::BTN_UP).unwrap().states & ST_ENABLED, 0);

        // Go back up via BTN_UP
        let (out, _) = handle_semantic_act(&mut st, sem_id::BTN_UP, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.root_id, 0);
    }

    #[test]
    fn semantic_act_handles_rescan_ext_filter_and_unknown_nodes() {
        let mut st = AppState::new(build_sample_tree());

        // Rescan triggers AppAction::Rescan
        let (out, act) = handle_semantic_act(&mut st, sem_id::BTN_RESCAN, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Rescan);

        // Selecting an extension row sets ext_filter
        let expected_ext = st.ext_stats[0].ext.clone();
        let (out, _) = handle_semantic_act(&mut st, sem_id::EXT_ROW_BASE, SemanticAction::Select);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.ext_filter.as_deref(), Some(expected_ext.as_str()));

        // Focusing treemap canvas succeeds
        let (out, _) = handle_semantic_act(&mut st, sem_id::PANEL_TREEMAP, SemanticAction::Focus);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(st.focused_node, Some(sem_id::PANEL_TREEMAP));

        // Unknown node ID returns NotFound, unsupported action returns Unsupported
        let (out, _) = handle_semantic_act(&mut st, 9999, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::NotFound);
        let (out, _) = handle_semantic_act(
            &mut st,
            sem_id::BTN_RESCAN,
            SemanticAction::SetValue("invalid"),
        );
        assert_eq!(out, SemanticOutcome::Unsupported);

        // Alt+F4 helper works consistently
        assert!(app_semantic::is_alt_f4(app_semantic::VK_F4, app_semantic::MOD_ALT_BIT));
        assert!(!app_semantic::is_alt_f4(app_semantic::VK_F4, 0));
    }

    #[test]
    fn semantic_act_largest_files_invoke_drills_into_parent() {
        let mut st = AppState::new(build_sample_tree());
        st.set_view(ViewTab::LargestFiles);
        let top_file = st.largest_files[0];
        let expected_parent = st.tree.get(top_file).unwrap().parent.unwrap();

        let (out, act) =
            handle_semantic_act(&mut st, sem_id::LARGEST_ROW_BASE, SemanticAction::Invoke);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(act, AppAction::Redraw);
        assert_eq!(st.view, ViewTab::TreemapTree);
        assert_eq!(st.root_id, expected_parent);
        assert_eq!(st.selected_id, top_file);

        let tree = build_semantic_tree(&st);
        tree.assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn v3_commands_scan_drill_sort_filter_zoom_export_and_bounded_logger() {
        let mut st = AppState::new(build_sample_tree());

        // SetValue fallback on NID_APP_CTL -> Command
        let (out, act) = dispatch_logged(
            &mut st,
            sem_id::NID_APP_CTL,
            1,
            Some(SemanticAction::SetValue("scan")),
            100,
        );
        assert_eq!((out, act), (SemanticOutcome::Ok, AppAction::Rescan));
        assert_eq!(st.sem_log.last().unwrap().kind, LogKind::Cmd);

        // Drill, up, reset, expand, collapse, sort, filter, zoom, depth, export
        for (idx, cmd) in [
            "drill apps",
            "up",
            "select projects",
            "collapse projects",
            "expand projects",
            "sort name",
            "sort size_asc",
            "sort files",
            "sort size_desc",
            "filter.ext .elf",
            "filter.min_size 100000",
            "filter.search kernel",
            "filter.clear",
            "find browser_core.fmp",
            "depth 2",
            "depth +2",
            "zoom in",
            "zoom out",
            "zoom reset",
            "labels off",
            "labels on",
            "cushion off",
            "cushion on",
            "scroll tree down",
            "scroll tree top",
            "tab largest",
            "scroll down",
            "scroll top",
            "tab extensions",
            "scroll down",
            "tab treemap",
            "reset",
            "help",
            "schema",
            "status",
        ]
        .iter()
        .enumerate()
        {
            let (o, _) = dispatch_logged(
                &mut st,
                sem_id::NID_APP_CTL,
                10 + idx as u32,
                Some(SemanticAction::Command(cmd)),
                200 + (idx as u64) * 600,
            );
            assert_eq!(o, SemanticOutcome::Ok, "treemap command failed: {cmd}");
        }

        // Export formats: JSON (validated!), CSV, Text
        for (fmt_cmd, expected_fmt) in [
            ("export json", ExportFormat::Json),
            ("export csv", ExportFormat::Csv),
            ("export text", ExportFormat::Text),
        ] {
            let (o, a) = dispatch_logged(
                &mut st,
                sem_id::NID_APP_CTL,
                80,
                Some(SemanticAction::Command(fmt_cmd)),
                30_000,
            );
            assert_eq!((o, a), (SemanticOutcome::Ok, AppAction::ExportReport(expected_fmt)));
        }
        let json_report = st.export_report(ExportFormat::Json);
        validate_json(&json_report).expect("exported JSON report must be valid JSON");

        // Scroll & Adjust on ScrollAreas & Canvas
        assert_eq!(
            dispatch_logged(&mut st, sem_id::LIST_TREE, 90, Some(SemanticAction::Scroll("down")), 31_000).0,
            SemanticOutcome::Ok
        );
        assert_eq!(
            dispatch_logged(&mut st, sem_id::PANEL_TREEMAP, 91, Some(SemanticAction::Adjust("3")), 31_600).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.max_depth, 3);

        // Clamping check + malformed commands return Unsupported cleanly
        assert_eq!(
            handle_semantic_act(&mut st, sem_id::NID_APP_CTL, SemanticAction::Command("depth 99")).0,
            SemanticOutcome::Ok
        );
        assert_eq!(st.max_depth, 6);
        for bad in ["", "unknown_cmd", "tab bogus", "sort random", "depth bogus", "export yaml"] {
            assert_eq!(
                handle_semantic_act(&mut st, sem_id::NID_APP_CTL, SemanticAction::Command(bad)).0,
                SemanticOutcome::Unsupported,
                "expected Unsupported for {bad:?}"
            );
        }

        // Verify strict logger ring bound, 500ms coalescing, and redaction
        assert_logger_bounded_and_redacted(&mut st.sem_log);
        build_semantic_tree(&st).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let st = AppState::new(build_sample_tree());
        let json = schema_json(&st);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "treemap schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        validate_json(&json).expect("treemap schema_json must be valid JSON");
        assert!(json.contains("\"app_id\":\"treemap\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(json.contains(&needle), "missing command verb {}", cmd.verb);
        }
        let disk = include_str!("../semantic.schema.json").trim();
        validate_json(disk).expect("checked-in semantic.schema.json must be valid JSON");
        assert!(disk.len() <= SCHEMA_JSON_MAX);
        assert_eq!(
            disk, json,
            "checked-in semantic.schema.json must match schema_json(&AppState::new(build_sample_tree()))"
        );
    }
}
