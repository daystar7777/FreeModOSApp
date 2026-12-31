//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! `OP_SEMANTIC_ACT` dispatcher for QuickBar.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_SCROLL, ST_ENABLED, ST_INTERACTIVE, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    now_ms, ActionEffect, DockItemKind, FocusField, HitTarget, InspectorBtn, Layout,
    QuickBarState, UtilityBtn, DOCK_COUNT, DOCK_ITEMS, QUICK_CHIPS,
};
use crate::model::{Scope, ThemeMode};

pub const APP_ID: &str = "quickbar";
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// ===========================================================================
// Stable Semantic Node IDs (`NID_APP_CTL = 1` reserved by `app_semantic`)
// ===========================================================================

// Scope Tabs (10..=14)
pub const ID_SCOPE_BASE: u32 = 10;

// Utility Toolbar Buttons (15..=20)
pub const ID_UTIL_RESCAN: u32 = 15;
pub const ID_UTIL_SAVE: u32 = 16;
pub const ID_UTIL_LOAD: u32 = 17;
pub const ID_UTIL_EXPORT_JSON: u32 = 18;
pub const ID_UTIL_EXPORT_MD: u32 = 19;
pub const ID_UTIL_THEME: u32 = 20;

// Spotlight Search Bar & Primary Actions (21..=24)
pub const ID_QUERY_INPUT: u32 = 21;
pub const ID_BTN_CLEAR_QUERY: u32 = 22;
pub const ID_BTN_RUN_PRIMARY: u32 = 23;
pub const ID_BTN_COPY_PRIMARY: u32 = 24;

// Quick-Try Chips (25..=30)
pub const ID_QUICK_CHIP_BASE: u32 = 25;

// Instant Answer Readout & Actions (32..=34)
pub const ID_INSTANT_LABEL: u32 = 32;
pub const ID_BTN_INSTANT_COPY: u32 = 33;
pub const ID_BTN_INSTANT_COPY_ALT: u32 = 34;

// Result List Controls, ScrollArea Parent & Visible Items (36..=47)
pub const ID_BTN_SCROLL_UP: u32 = 36;
pub const ID_BTN_SCROLL_DOWN: u32 = 37;
pub const ID_RESULTS_SCROLL: u32 = 38;
pub const ID_RESULT_ROW_BASE: u32 = 40; // 40..=47 (up to 8 visible rows, parent_id = ID_RESULTS_SCROLL)

// Inspector Actions (50..=55)
pub const ID_INSP_EXEC: u32 = 50;
pub const ID_INSP_COPY: u32 = 51;
pub const ID_INSP_COPY_ALT: u32 = 52;
pub const ID_INSP_PIN: u32 = 53;
pub const ID_INSP_EDIT: u32 = 54;
pub const ID_INSP_DELETE: u32 = 55;

// Snippet & Workflow Composer Form (60..=67)
pub const ID_SNIP_TITLE: u32 = 60;
pub const ID_SNIP_ALIAS: u32 = 61;
pub const ID_SNIP_CAT: u32 = 62;
pub const ID_SNIP_BODY: u32 = 63;
pub const ID_SNIP_WORKFLOW_CHK: u32 = 64;
pub const ID_SNIP_PINNED_CHK: u32 = 65;
pub const ID_SNIP_SAVE_BTN: u32 = 66;
pub const ID_SNIP_RESET_BTN: u32 = 67;

// Pinned Quick-Launch Dock (70..=75)
pub const ID_DOCK_BASE: u32 = 70;

// Informative Labels (80..=83)
pub const ID_MATCH_COUNT_LBL: u32 = 80;
pub const ID_INSPECTOR_HEADING: u32 = 81;
pub const ID_STATUS_LEFT: u32 = 82;
pub const ID_STATUS_RIGHT: u32 = 83;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "query",
        args: "<TEXT>",
        summary: "Set launcher search or calc/unit/color expr",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear search query",
    },
    CommandSpec {
        verb: "scope",
        args: "<all|apps|files|snippets|tools>",
        summary: "Switch active command palette scope",
    },
    CommandSpec {
        verb: "run",
        args: "",
        summary: "Execute primary answer or selected item",
    },
    CommandSpec {
        verb: "copy",
        args: "[alt]",
        summary: "Copy primary or alt answer/item",
    },
    CommandSpec {
        verb: "select",
        args: "<idx|up|down|top|bottom>",
        summary: "Select result row by index or step",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll results list viewport",
    },
    CommandSpec {
        verb: "chip",
        args: "<0..5>",
        summary: "Trigger quick-try instant expression chip",
    },
    CommandSpec {
        verb: "dock",
        args: "<0..5>",
        summary: "Trigger pinned quick-launch dock action",
    },
    CommandSpec {
        verb: "history",
        args: "<idx|list|clear>",
        summary: "Recall, list, or clear query history",
    },
    CommandSpec {
        verb: "snippet.new",
        args: "title=<T> body=<B> [alias=<A>] [cat=<C>] [pin=<on|off>]",
        summary: "Create and save custom snippet/workflow",
    },
    CommandSpec {
        verb: "snippet.edit",
        args: "",
        summary: "Load selected snippet into composer",
    },
    CommandSpec {
        verb: "snippet.save",
        args: "",
        summary: "Save snippet composer form",
    },
    CommandSpec {
        verb: "snippet.reset",
        args: "",
        summary: "Reset snippet composer form",
    },
    CommandSpec {
        verb: "snippet.pin",
        args: "",
        summary: "Toggle pin on selected snippet",
    },
    CommandSpec {
        verb: "snippet.delete",
        args: "",
        summary: "Delete selected snippet",
    },
    CommandSpec {
        verb: "rescan",
        args: "",
        summary: "Rescan OS apps and /home files",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Atomically save QuickBar config",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Reload saved QuickBar config",
    },
    CommandSpec {
        verb: "export",
        args: "<json|md>",
        summary: "Export config JSON or workflows Markdown",
    },
    CommandSpec {
        verb: "theme",
        args: "<toggle|dark|light>",
        summary: "Switch dark or light palette theme",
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
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh launcher summary status",
    },
];

pub fn build_semantic_tree(state: &QuickBarState) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Semantic Control v3 Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = match &state.instant {
        Some(inst) => format!(
            "Scope {} | {} | {} hits",
            state.scope.label(),
            inst.primary_label(),
            state.hits.len()
        ),
        None => format!(
            "Scope {} | {} hits | {} apps {} snips",
            state.scope.label(),
            state.hits.len(),
            state.apps.len(),
            state.config.snippets.len()
        ),
    };
    tree.app_control(Layout::app_ctl_rect(), "QuickBar Control", &ctl_summary);

    // 1. 5 Scope Tabs
    for (i, &sc) in Scope::ALL_SCOPES.iter().enumerate() {
        let lbl = format!("Scope: {} ({})", sc.label(), state.scope_count(sc));
        tree.tab(
            ID_SCOPE_BASE + i as u32,
            Layout::scope_tab_rect(i),
            &lbl,
            state.scope == sc,
            false,
        );
    }

    // 2. 6 Utility Toolbar Buttons
    let util_labels = [
        (ID_UTIL_RESCAN, "Rescan OS Apps and Home Files"),
        (ID_UTIL_SAVE, "Save Config Atomically"),
        (ID_UTIL_LOAD, "Reload Saved Config"),
        (ID_UTIL_EXPORT_JSON, "Export Config JSON"),
        (ID_UTIL_EXPORT_MD, "Export Workflows Markdown"),
        (ID_UTIL_THEME, "Toggle Dark or Light Theme"),
    ];
    for (i, &(nid, lbl)) in util_labels.iter().enumerate() {
        tree.button(nid, Layout::utility_btn_rect(i), lbl, true, false);
    }

    // 3. Spotlight Search Textbox + Primary Action Buttons
    tree.textbox(
        ID_QUERY_INPUT,
        Layout::query_input_rect(),
        "Command Search Query",
        &state.query,
        state.focus == FocusField::Query,
    );
    tree.button(
        ID_BTN_CLEAR_QUERY,
        Layout::clear_query_rect(),
        "Clear Search Query",
        true,
        false,
    );
    tree.button(
        ID_BTN_RUN_PRIMARY,
        Layout::run_primary_rect(),
        "Run or Launch Primary Result",
        true,
        false,
    );
    tree.button(
        ID_BTN_COPY_PRIMARY,
        Layout::copy_primary_rect(),
        "Copy Primary Answer or Item",
        true,
        false,
    );

    // 4. 6 Quick-Try Instant Chips
    for (i, &(_, expr)) in QUICK_CHIPS.iter().enumerate() {
        let lbl = format!("Try Instant Query: {expr}");
        tree.button(
            ID_QUICK_CHIP_BASE + i as u32,
            Layout::quick_chip_rect(i),
            &lbl,
            true,
            state.query.trim() == expr,
        );
    }

    // Match Count Summary Label
    tree.label_val(
        ID_MATCH_COUNT_LBL,
        Layout::match_pill_rect(),
        "Active Results",
        &format!("{} matches in {}", state.hits.len(), state.scope.label()),
    );

    // 5. Instant Answer Hero Card (when active)
    let has_instant = state.instant.is_some();
    if let Some(inst) = &state.instant {
        tree.label_val(
            ID_INSTANT_LABEL,
            Layout::instant_card_rect(),
            &format!("Instant {} Answer", inst.kind_badge()),
            &inst.primary_label(),
        );
        tree.button(
            ID_BTN_INSTANT_COPY,
            Layout::instant_copy_primary_rect(),
            "Copy Instant Answer",
            true,
            false,
        );
        tree.button(
            ID_BTN_INSTANT_COPY_ALT,
            Layout::instant_copy_alt_rect(),
            "Copy Secondary Format (Hex or HSL)",
            true,
            false,
        );
    }

    // 6. Scroll Buttons + ScrollArea Container + Visible Result ListItems (`parent_id = ID_RESULTS_SCROLL`)
    tree.button(
        ID_BTN_SCROLL_UP,
        Layout::scroll_up_rect(has_instant),
        "Scroll Results Up",
        state.scroll > 0,
        false,
    );
    let vis_cap = state.visible_rows_cap();
    tree.button(
        ID_BTN_SCROLL_DOWN,
        Layout::scroll_down_rect(has_instant),
        "Scroll Results Down",
        state.scroll + vis_cap < state.hits.len(),
        false,
    );

    let vis_count = state.hits.len().saturating_sub(state.scroll).min(vis_cap);
    let scroll_val = if state.hits.is_empty() {
        String::from("0 results")
    } else {
        format!(
            "{}-{} of {} (sel #{})",
            state.scroll + 1,
            state.scroll + vis_count,
            state.hits.len(),
            state.selected + 1
        )
    };
    tree.push(
        ID_RESULTS_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        Layout::results_scroll_rect(has_instant),
        "Launcher Results List",
        &scroll_val,
    );

    for vi in 0..vis_count {
        let idx = state.scroll + vi;
        if let Some(hit) = state.hits.get(idx) {
            let lbl = format!("[{}] {}", hit.badge, hit.title);
            let val = format!("{} ({})", hit.right_tag, hit.subtitle);
            tree.list_item_in(
                ID_RESULT_ROW_BASE + vi as u32,
                ID_RESULTS_SCROLL,
                Layout::result_row_rect(vi, has_instant),
                &lbl,
                &val,
                idx == state.selected,
            );
        }
    }

    // 7. Right Pane Inspector Heading + 6 Inspector Action Buttons
    let insp_heading = state
        .selected_hit()
        .map(|h| format!("Inspector: [{}] {}", h.badge, h.title))
        .unwrap_or_else(|| String::from("Inspector: Instant Evaluator"));
    tree.heading(
        ID_INSPECTOR_HEADING,
        gui_core::Rect::from_xywh(526, 152, 312, 22),
        &insp_heading,
    );
    let insp_btns = [
        (ID_INSP_EXEC, "Launch or Run Selected Item"),
        (ID_INSP_COPY, "Copy Selected Item Value"),
        (ID_INSP_COPY_ALT, "Copy Selected Item Alias or Secondary"),
        (ID_INSP_PIN, "Pin or Unpin Selected Snippet"),
        (ID_INSP_EDIT, "Load Selected Snippet into Composer"),
        (ID_INSP_DELETE, "Delete Selected Snippet"),
    ];
    for (i, &(nid, lbl)) in insp_btns.iter().enumerate() {
        tree.button(nid, Layout::inspector_btn_rect(i), lbl, true, false);
    }

    // 8. Right Pane Custom Snippet & Workflow Composer (8 interactive controls)
    tree.textbox(
        ID_SNIP_TITLE,
        Layout::snip_title_rect(),
        "Snippet Title",
        &state.form_title,
        state.focus == FocusField::SnippetTitle,
    );
    tree.textbox(
        ID_SNIP_ALIAS,
        Layout::snip_alias_rect(),
        "Snippet Alias",
        &state.form_alias,
        state.focus == FocusField::SnippetAlias,
    );
    tree.textbox(
        ID_SNIP_CAT,
        Layout::snip_cat_rect(),
        "Snippet Category",
        &state.form_category,
        state.focus == FocusField::SnippetCategory,
    );
    tree.textbox(
        ID_SNIP_BODY,
        Layout::snip_body_rect(),
        "Snippet Content or Command",
        &state.form_body,
        state.focus == FocusField::SnippetBody,
    );
    tree.checkbox(
        ID_SNIP_WORKFLOW_CHK,
        Layout::snip_workflow_chk_rect(),
        "Mark as Shell Workflow",
        state.form_is_workflow,
        true,
    );
    tree.checkbox(
        ID_SNIP_PINNED_CHK,
        Layout::snip_pinned_chk_rect(),
        "Pin Snippet to Top",
        state.form_pinned,
        true,
    );
    tree.button(
        ID_SNIP_SAVE_BTN,
        Layout::snip_save_btn_rect(),
        "Save Custom Snippet",
        true,
        false,
    );
    tree.button(
        ID_SNIP_RESET_BTN,
        Layout::snip_reset_btn_rect(),
        "Reset Snippet Composer",
        true,
        false,
    );

    // 9. Pinned Quick-Launch Dock (6 always-present quick actions)
    for i in 0..DOCK_COUNT {
        let lbl = match DOCK_ITEMS[i] {
            DockItemKind::App { label, .. } => format!("Quick Launch: {label}"),
            DockItemKind::SnippetAlias { label, .. } => format!("Quick Workflow: {label}"),
        };
        tree.button(
            ID_DOCK_BASE + i as u32,
            Layout::dock_btn_rect(i),
            &lbl,
            true,
            false,
        );
    }

    // 10. Status Bar Labels
    tree.label_val(
        ID_STATUS_LEFT,
        Layout::status_left_rect(),
        "Status",
        &state.status_text,
    );
    tree.label_val(
        ID_STATUS_RIGHT,
        Layout::status_right_rect(),
        "Summary",
        &format!(
            "{} Apps · {} Files · {} Snippets",
            state.apps.len(),
            state.files.len(),
            state.config.snippets.len()
        ),
    );

    tree
}

/// Produce compact valid JSON (`<= 8 KiB`) describing QuickBar's Semantic Control v3 schema.
pub fn schema_json(state: &QuickBarState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json(APP_ID, APP_VERSION, COMMANDS, &tree)
}

/// Merge entries logged inside domain/file operations during semantic dispatch back into `dst`.
pub fn merge_semantic_log(dst: &mut SemanticLogger, src: &SemanticLogger, fallback_act_id: u32) {
    for e in src.entries() {
        dst.record(
            e.ts_ms,
            e.node_id,
            if e.act_id != 0 { e.act_id } else { fallback_act_id },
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

fn handle_results_scroll(state: &mut QuickBarState, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cap = state.visible_rows_cap().max(1);
    let max_scroll = state.hits.len().saturating_sub(cap);
    if verb_eq(s, "up") {
        state.scroll_list(-1);
    } else if verb_eq(s, "down") {
        state.scroll_list(1);
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        state.scroll_list(-(cap as i32));
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        state.scroll_list(cap as i32);
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        state.scroll = 0;
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        state.scroll = max_scroll;
    } else if let Some(v) = parse_adjust_delta(s, state.scroll as i32, 2, 0, max_scroll as i32) {
        state.scroll = v.max(0) as usize;
    } else {
        return SemanticOutcome::Unsupported;
    }
    state.set_status(format!("Results scroll {}/{}", state.scroll, max_scroll), false);
    SemanticOutcome::Ok
}

fn handle_results_adjust(state: &mut QuickBarState, raw: &str) -> SemanticOutcome {
    if state.hits.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_idx = (state.hits.len() - 1) as i32;
    let Some(next) = parse_adjust_delta(raw, state.selected as i32, 1, 0, max_idx) else {
        return SemanticOutcome::Unsupported;
    };
    state.select_hit_index(next.max(0) as usize);
    SemanticOutcome::Ok
}

fn parse_scope_strict(s: &str) -> Option<Scope> {
    let t = s.trim();
    if verb_eq(t, "all") {
        Some(Scope::All)
    } else if verb_eq(t, "apps") || verb_eq(t, "app") {
        Some(Scope::Apps)
    } else if verb_eq(t, "files") || verb_eq(t, "file") {
        Some(Scope::Files)
    } else if verb_eq(t, "snippets") || verb_eq(t, "snippet") || verb_eq(t, "workflows") {
        Some(Scope::Snippets)
    } else if verb_eq(t, "tools") || verb_eq(t, "tool") {
        Some(Scope::Tools)
    } else {
        None
    }
}

fn parse_bool_flag(s: &str) -> Option<bool> {
    let t = s.trim();
    if verb_eq(t, "on") || verb_eq(t, "true") || t == "1" {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || t == "0" {
        Some(false)
    } else {
        None
    }
}

/// Execute a Semantic Control v3 command string against `QuickBarState`.
pub fn execute_command(
    state: &mut QuickBarState,
    raw: &str,
    effect_out: &mut ActionEffect,
) -> SemanticOutcome {
    *effect_out = ActionEffect::None;
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let outcome = execute_command_inner(state, verb, args, effect_out);
    if outcome == SemanticOutcome::Ok {
        let detail = if args.is_empty() { "ok" } else { args };
        state
            .sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, verb, "QuickBar Control", detail);
    }
    outcome
}

fn execute_command_inner(
    state: &mut QuickBarState,
    verb: &str,
    args: &str,
    effect_out: &mut ActionEffect,
) -> SemanticOutcome {
    if verb_eq(verb, "query") {
        state.focus = FocusField::Query;
        state.set_query(args);
        if args.trim().is_empty() {
            state.set_status("Search cleared", false);
        } else {
            state.set_status(format!("Query '{}' ({} matches)", state.query, state.hits.len()), false);
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "clear") {
        *effect_out = state.handle_click(HitTarget::ClearQuery);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scope") {
        let (tok, _) = parse_command_line(args);
        let Some(sc) = parse_scope_strict(tok) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_scope(sc);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "run") {
        *effect_out = state.execute_primary();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "copy") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "primary") {
            *effect_out = state.copy_primary();
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "alt") || verb_eq(tok, "secondary") {
            *effect_out = state.copy_instant_secondary();
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "select") {
        let (tok, _) = parse_command_line(args);
        if state.hits.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(tok, "up") {
            state.move_selection(-1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "down") {
            state.move_selection(1);
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "top") || verb_eq(tok, "first") {
            state.select_hit_index(0);
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "bottom") || verb_eq(tok, "last") {
            state.select_hit_index(state.hits.len() - 1);
            return SemanticOutcome::Ok;
        }
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.select_hit_index(idx) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "scroll") {
        return handle_results_scroll(state, args);
    }

    if verb_eq(verb, "chip") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= QUICK_CHIPS.len() {
            return SemanticOutcome::Unsupported;
        }
        *effect_out = state.handle_click(HitTarget::QuickChip(idx));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dock") {
        let (tok, _) = parse_command_line(args);
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        if idx >= DOCK_COUNT {
            return SemanticOutcome::Unsupported;
        }
        *effect_out = state.trigger_dock(idx);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "history") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "list") {
            let joined = state.config.recent_queries.join(" | ");
            state.set_status(
                format!(
                    "History ({}): {}",
                    state.config.recent_queries.len(),
                    if joined.is_empty() { "(empty)" } else { &joined }
                ),
                false,
            );
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "clear") {
            state.clear_recent_queries();
            return SemanticOutcome::Ok;
        }
        let Ok(idx) = tok.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if state.recall_recent_query(idx) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "snippet.new") {
        let Some(title) = parse_kv_arg(args, "title") else {
            return SemanticOutcome::Unsupported;
        };
        let Some(body) = parse_kv_arg(args, "body") else {
            return SemanticOutcome::Unsupported;
        };
        if title.trim().is_empty() || body.trim().is_empty() {
            return SemanticOutcome::Unsupported;
        }
        state.editing_snippet_id = None;
        state.form_title = String::from(title);
        state.form_alias = parse_kv_arg(args, "alias")
            .unwrap_or("")
            .to_ascii_lowercase();
        state.form_category = String::from(parse_kv_arg(args, "cat").unwrap_or("Custom"));
        state.form_body = String::from(body);
        if let Some(wf) = parse_kv_arg(args, "workflow").and_then(parse_bool_flag) {
            state.form_is_workflow = wf;
        }
        if let Some(pin) = parse_kv_arg(args, "pin").and_then(parse_bool_flag) {
            state.form_pinned = pin;
        }
        if state.save_snippet_from_form().is_some() {
            *effect_out = ActionEffect::SaveConfig;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "snippet.edit") {
        return if state.load_selected_snippet_into_form() {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "snippet.save") {
        if state.save_snippet_from_form().is_some() {
            *effect_out = ActionEffect::SaveConfig;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "snippet.reset") {
        state.reset_snippet_form();
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "snippet.pin") {
        return if state.toggle_pin_selected_snippet() {
            *effect_out = ActionEffect::SaveConfig;
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "snippet.delete") {
        return if state.delete_selected_snippet() {
            *effect_out = ActionEffect::SaveConfig;
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }

    if verb_eq(verb, "rescan") {
        *effect_out = ActionEffect::RescanOs;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        *effect_out = ActionEffect::SaveConfig;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        *effect_out = ActionEffect::LoadConfig;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (tok, _) = parse_command_line(args);
        if verb_eq(tok, "json") {
            *effect_out = ActionEffect::ExportJson;
            return SemanticOutcome::Ok;
        }
        if verb_eq(tok, "md") || verb_eq(tok, "markdown") {
            *effect_out = ActionEffect::ExportMarkdown;
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "theme") {
        let (tok, _) = parse_command_line(args);
        if tok.is_empty() || verb_eq(tok, "toggle") {
            state.config.theme = state.config.theme.toggle();
        } else if verb_eq(tok, "dark") {
            state.config.theme = ThemeMode::DarkObsidian;
        } else if verb_eq(tok, "light") {
            state.config.theme = ThemeMode::LightFrost;
        } else {
            return SemanticOutcome::Unsupported;
        }
        state.set_status(format!("Theme -> {}", state.config.theme.slug()), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        let mut verbs = String::new();
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                verbs.push(',');
            }
            verbs.push_str(c.verb);
        }
        state.set_status(format!("Commands ({}): {}", COMMANDS.len(), verbs), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        state.set_status(
            format!(
                "Schema v3: {} v{} ({} cmds, {} B)",
                APP_ID,
                APP_VERSION,
                COMMANDS.len(),
                json.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        state.set_status(
            format!(
                "Scope {} | {} hits | {} apps, {} files, {} snippets | theme {}",
                state.scope.label(),
                state.hits.len(),
                state.apps.len(),
                state.files.len(),
                state.config.snippets.len(),
                state.config.theme.slug()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut QuickBarState,
    node_id: u32,
    action: SemanticAction<'_>,
    effect_out: &mut ActionEffect,
) -> SemanticOutcome {
    *effect_out = ActionEffect::None;

    // 0. Reserved App Command Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, effect_out)
            }
            SemanticAction::Invoke | SemanticAction::Focus => {
                execute_command(state, "status", effect_out)
            }
            SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_) => SemanticOutcome::Unsupported,
        };
    }

    // Scope Tabs (10..=14)
    if (ID_SCOPE_BASE..ID_SCOPE_BASE + 5).contains(&node_id) {
        let idx = (node_id - ID_SCOPE_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                *effect_out = state.handle_click(HitTarget::ScopeTab(idx));
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        };
    }

    // Utility Toolbar (15..=20)
    if (ID_UTIL_RESCAN..=ID_UTIL_THEME).contains(&node_id) {
        let idx = (node_id - ID_UTIL_RESCAN) as usize;
        if let Some(&btn) = UtilityBtn::ALL.get(idx) {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    *effect_out = state.handle_click(HitTarget::Utility(btn));
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(_)
                | SemanticAction::Select
                | SemanticAction::Focus
                | SemanticAction::Scroll(_)
                | SemanticAction::Adjust(_)
                | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
            };
        }
        return SemanticOutcome::NotFound;
    }

    // Quick-Try Chips (25..=30)
    if (ID_QUICK_CHIP_BASE..ID_QUICK_CHIP_BASE + QUICK_CHIPS.len() as u32).contains(&node_id) {
        let idx = (node_id - ID_QUICK_CHIP_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                *effect_out = state.handle_click(HitTarget::QuickChip(idx));
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Focus
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        };
    }

    // Result List Items (40..=47)
    let vis_cap = state.visible_rows_cap();
    if (ID_RESULT_ROW_BASE..ID_RESULT_ROW_BASE + vis_cap as u32).contains(&node_id) {
        let vi = (node_id - ID_RESULT_ROW_BASE) as usize;
        let idx = state.scroll + vi;
        if idx >= state.hits.len() {
            return SemanticOutcome::NotFound;
        }
        return match action {
            SemanticAction::Select | SemanticAction::Focus => {
                state.select_hit_index(idx);
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                state.selected = idx;
                *effect_out = state.execute_selected();
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_results_scroll(state, arg),
            SemanticAction::Adjust(arg) => handle_results_adjust(state, arg),
            SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        };
    }

    // Inspector Actions (50..=55)
    if (ID_INSP_EXEC..=ID_INSP_DELETE).contains(&node_id) {
        let idx = (node_id - ID_INSP_EXEC) as usize;
        if let Some(&btn) = InspectorBtn::ALL.get(idx) {
            return match action {
                SemanticAction::Invoke | SemanticAction::Toggle => {
                    *effect_out = state.handle_click(HitTarget::Inspector(btn));
                    SemanticOutcome::Ok
                }
                SemanticAction::SetValue(_)
                | SemanticAction::Select
                | SemanticAction::Focus
                | SemanticAction::Scroll(_)
                | SemanticAction::Adjust(_)
                | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
            };
        }
        return SemanticOutcome::NotFound;
    }

    // Dock Buttons (70..=75)
    if (ID_DOCK_BASE..ID_DOCK_BASE + DOCK_COUNT as u32).contains(&node_id) {
        let idx = (node_id - ID_DOCK_BASE) as usize;
        return match action {
            SemanticAction::Invoke => {
                *effect_out = state.trigger_dock(idx);
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Focus
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_)
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        ID_QUERY_INPUT => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::Query;
                state.set_query(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::Query;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                *effect_out = state.execute_primary();
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) => execute_command(state, cmd, effect_out),
            SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Scroll(_)
            | SemanticAction::Adjust(_) => SemanticOutcome::Unsupported,
        },
        ID_BTN_CLEAR_QUERY => match action {
            SemanticAction::Invoke => {
                *effect_out = state.handle_click(HitTarget::ClearQuery);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RUN_PRIMARY => match action {
            SemanticAction::Invoke => {
                *effect_out = state.execute_primary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_COPY_PRIMARY => match action {
            SemanticAction::Invoke => {
                *effect_out = state.copy_primary();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_INSTANT_COPY => {
            if state.instant.is_none() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    *effect_out = state.copy_primary();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_INSTANT_COPY_ALT => {
            if state.instant.is_none() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Invoke => {
                    *effect_out = state.copy_instant_secondary();
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        ID_BTN_SCROLL_UP => match action {
            SemanticAction::Invoke => {
                state.scroll_list(-2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_results_scroll(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_SCROLL_DOWN => match action {
            SemanticAction::Invoke => {
                state.scroll_list(2);
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(arg) => handle_results_scroll(state, arg),
            _ => SemanticOutcome::Unsupported,
        },
        ID_RESULTS_SCROLL => match action {
            SemanticAction::Scroll(arg) => handle_results_scroll(state, arg),
            SemanticAction::Adjust(arg) => handle_results_adjust(state, arg),
            SemanticAction::Focus => SemanticOutcome::Ok,
            SemanticAction::Invoke
            | SemanticAction::SetValue(_)
            | SemanticAction::Toggle
            | SemanticAction::Select
            | SemanticAction::Command(_) => SemanticOutcome::Unsupported,
        },
        ID_SNIP_TITLE => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetTitle;
                state.form_title = String::from(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetTitle;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_ALIAS => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetAlias;
                state.form_alias = v.to_ascii_lowercase();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetAlias;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_CAT => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetCategory;
                state.form_category = String::from(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetCategory;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_BODY => match action {
            SemanticAction::SetValue(v) => {
                state.focus = FocusField::SnippetBody;
                state.form_body = String::from(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::SnippetBody;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_WORKFLOW_CHK => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.form_is_workflow = !state.form_is_workflow;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_PINNED_CHK => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.form_pinned = !state.form_pinned;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_SAVE_BTN => match action {
            SemanticAction::Invoke => {
                *effect_out = state.handle_click(HitTarget::SnipSaveBtn);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_SNIP_RESET_BTN => match action {
            SemanticAction::Invoke => {
                state.reset_snippet_form();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => {
            let tree = build_semantic_tree(state);
            if tree.find(node_id).is_some() {
                SemanticOutcome::Unsupported
            } else {
                SemanticOutcome::NotFound
            }
        }
    }
}
