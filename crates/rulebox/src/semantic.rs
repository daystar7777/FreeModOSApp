//! OS-Native Semantic Control v3 tree builder, `NID_APP_CTL` command catalog & JSON schema
//! generator, and full 8-action `OP_SEMANTIC_ACT` dispatcher for RuleBox.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes 55–75 labeled interactive controls (strictly >= 45 and <= MAX_NODES = 120).

use alloc::format;
use alloc::string::String;
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED,
    ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    expand_rename_pattern, rule_matches_entry, FocusField, Layout, RuleBoxState, RuleCrudBtn,
    ToolbarBtn, MAX_VIS_ROWS, MAX_VIS_RULES, WATCH_PRESETS,
};
use crate::model::{
    ConflictPolicy, DiskEntry, FilterMode, MatchMode, RightTab, RuleAction, SourceMode, ThemeMode,
};

// ===========================================================================
// Stable Semantic Node IDs (NID_APP_CTL = 1 reserved by app_semantic)
// ===========================================================================

// Top Toolbar (10..=21)
pub const ID_BTN_DRY_RUN: u32 = 10;
pub const ID_BTN_APPLY: u32 = 11;
pub const ID_BTN_UNDO_RUN: u32 = 12;
pub const ID_BTN_SOURCE_MODE: u32 = 13;
pub const ID_BTN_SAVE_RULES: u32 = 14;
pub const ID_BTN_LOAD_RULES: u32 = 15;
pub const ID_BTN_EXPORT_JSON: u32 = 16;
pub const ID_BTN_EXPORT_MD: u32 = 17;
pub const ID_BTN_EXPORT_CSV: u32 = 18;
pub const ID_BTN_FILTER: u32 = 19;
pub const ID_BTN_RESET_PRESETS: u32 = 20;
pub const ID_BTN_THEME: u32 = 21;

// Left Sidebar CRUD & Scroll (22..=29)
pub const ID_BTN_RULE_ADD: u32 = 22;
pub const ID_BTN_RULE_DUP: u32 = 23;
pub const ID_BTN_RULE_UP: u32 = 24;
pub const ID_BTN_RULE_DOWN: u32 = 25;
pub const ID_BTN_RULE_DEL: u32 = 26;
pub const ID_BTN_RULE_ENABLE_ALL: u32 = 27;
pub const ID_BTN_RULE_SCROLL_UP: u32 = 28;
pub const ID_BTN_RULE_SCROLL_DOWN: u32 = 29;

// Left Sidebar Visible Rules (30..=36 checkboxes, 40..=46 select items; child of ID_RULES_SCROLL)
pub const ID_RULE_CHECK_BASE: u32 = 30;
pub const ID_RULE_ROW_BASE: u32 = 40;

// Custom Rule Editor (50..=71)
pub const ID_CHK_EDITOR_ENABLED: u32 = 50;
pub const ID_INPUT_RULE_NAME: u32 = 51;
pub const ID_INPUT_WATCH_FOLDER: u32 = 52;
pub const ID_INPUT_MATCH_PATTERN: u32 = 53;
pub const ID_INPUT_MIN_SIZE_KIB: u32 = 54;
pub const ID_INPUT_MAX_SIZE_KIB: u32 = 55;
pub const ID_INPUT_DEST_DIR: u32 = 56;
pub const ID_INPUT_RENAME_PATTERN: u32 = 57;

pub const ID_BTN_WATCH_PRESET_BASE: u32 = 58; // 58..=60

pub const ID_BTN_MATCH_EXT: u32 = 61;
pub const ID_BTN_MATCH_PREFIX: u32 = 62;
pub const ID_BTN_MATCH_CONTAINS: u32 = 63;
pub const ID_BTN_MATCH_GLOB: u32 = 64;

pub const ID_BTN_ACT_MOVE: u32 = 65;
pub const ID_BTN_ACT_COPY: u32 = 66;
pub const ID_BTN_ACT_RENAME: u32 = 67;
pub const ID_BTN_ACT_AUDIT: u32 = 68;

pub const ID_BTN_CONF_SKIP: u32 = 69;
pub const ID_BTN_CONF_SUFFIX: u32 = 70;
pub const ID_BTN_CONF_OVERWRITE: u32 = 71;

// Bottom-Right Preview / Log / Rollback Panel (72..=86; rows child of ID_TABLE_SCROLL)
pub const ID_TAB_DRY_RUN: u32 = 72;
pub const ID_TAB_EXEC_LOG: u32 = 73;
pub const ID_TAB_ROLLBACK: u32 = 74;
pub const ID_BTN_TABLE_UP: u32 = 75;
pub const ID_BTN_TABLE_DOWN: u32 = 76;
pub const ID_TABLE_ROW_BASE: u32 = 80; // 80..=86

// Read-Only Status / Guard Labels & ScrollArea Containers (90..=94)
pub const ID_LBL_RULE_SUMMARY: u32 = 90;
pub const ID_LBL_STATUS: u32 = 91;
pub const ID_LBL_GUARD: u32 = 92;
pub const ID_RULES_SCROLL: u32 = 93;
pub const ID_TABLE_SCROLL: u32 = 94;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "scan",
        args: "",
        summary: "Run read-only Dry-Run Scan against active source",
    },
    CommandSpec {
        verb: "apply",
        args: "",
        summary: "Execute enabled rules with full rollback journal",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Roll back the last Apply run in LIFO order",
    },
    CommandSpec {
        verb: "source",
        args: "<live|sandbox|toggle>",
        summary: "Switch between Live /home and 10-file Sandbox",
    },
    CommandSpec {
        verb: "rule.select",
        args: "<idx|id|name>",
        summary: "Select folder rule by 1-based index, id, or name",
    },
    CommandSpec {
        verb: "rule.add",
        args: "[name]",
        summary: "Add a new custom folder organization rule",
    },
    CommandSpec {
        verb: "rule.dup",
        args: "",
        summary: "Duplicate the currently selected rule",
    },
    CommandSpec {
        verb: "rule.delete",
        args: "",
        summary: "Delete the selected rule (keeps >= 1 rule)",
    },
    CommandSpec {
        verb: "rule.enable",
        args: "[on|off|toggle|all]",
        summary: "Enable, pause, or toggle selected or all rules",
    },
    CommandSpec {
        verb: "rule.priority",
        args: "<up|down|top|bottom|idx>",
        summary: "Reorder priority of the selected rule",
    },
    CommandSpec {
        verb: "rule.set",
        args: "<field>=<val> ...",
        summary: "Edit name/watch/match/pattern/min/max/action/dest/rename/conflict/tag",
    },
    CommandSpec {
        verb: "rule.test",
        args: "<filename> [size=<bytes>]",
        summary: "Test selected rule matching and rename output",
    },
    CommandSpec {
        verb: "watch.preset",
        args: "<0..2>",
        summary: "Set watch folder to /home, Downloads, or Inbox",
    },
    CommandSpec {
        verb: "tab",
        args: "<diff|log|rollback>",
        summary: "Switch Dry-Run Diff, Execution Log, or Rollback tab",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|matched|alerts|next>",
        summary: "Filter preview/execution rows",
    },
    CommandSpec {
        verb: "scroll",
        args: "<rules|table> <up|down|top|bottom|+N|-N>",
        summary: "Scroll rules sidebar or preview/log table",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save rules.json to /home/.appdata/rulebox",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Reload saved rules.json and run Dry-Run Scan",
    },
    CommandSpec {
        verb: "export",
        args: "<json|md|csv>",
        summary: "Export rules JSON or audit Markdown/CSV report",
    },
    CommandSpec {
        verb: "presets.reset",
        args: "",
        summary: "Restore 5 curated rules and 10-file Sandbox",
    },
    CommandSpec {
        verb: "theme",
        args: "<dark|light|toggle>",
        summary: "Switch Dark Slate or Light Paper theme",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available RuleBox commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic Control v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh rules, dry-run, rollback, and guard summary",
    },
];

/// Filesystem side effects requested by `handle_semantic_act`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SemanticEffects {
    pub dry_run: bool,
    pub apply_rules: bool,
    pub undo_run: bool,
    pub save_rules: bool,
    pub load_rules: bool,
    pub export_json: bool,
    pub export_md: bool,
    pub export_csv: bool,
}

/// Format compact valid Semantic Control v3 JSON schema (`<= 8 KiB`) for RuleBox.
pub fn schema_json(state: &RuleBoxState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("rulebox", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge entries emitted into a temporary `SemanticLogger` back into `dst`.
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

pub fn build_semantic_tree(state: &RuleBoxState) -> SemanticTree {
    let mut t = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`, titlebar rect)
    let enabled_cnt = state.rules.iter().filter(|r| r.enabled).count();
    let ctl_summary = format!(
        "rules={}/{} | {} | plan={} | rb={} | {}",
        enabled_cnt,
        state.rules.len(),
        state.source_mode.label(),
        state.dry_run_plan.len(),
        state.rollback_journal.len(),
        state.filter_mode.label()
    );
    t.app_control(Layout::app_control_rect(), "RuleBox Control", &ctl_summary);

    // 1. Top Toolbar (12 interactive buttons)
    t.button(
        ID_BTN_DRY_RUN,
        Layout::toolbar_btn(ToolbarBtn::DryRun),
        "Dry-Run Scan",
        true,
        false,
    );
    t.button(
        ID_BTN_APPLY,
        Layout::toolbar_btn(ToolbarBtn::Apply),
        "Apply Rules",
        true,
        false,
    );
    t.button(
        ID_BTN_UNDO_RUN,
        Layout::toolbar_btn(ToolbarBtn::UndoRun),
        "Undo Last Run",
        !state.rollback_journal.is_empty(),
        false,
    );
    let mut src_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if state.source_mode == SourceMode::SandboxDemo {
        src_st |= ST_SELECTED;
    }
    t.push(
        ID_BTN_SOURCE_MODE,
        Role::Button,
        src_st,
        Layout::toolbar_btn(ToolbarBtn::ToggleSource),
        &format!("Source Mode: {}", state.source_mode.label()),
        "",
    );
    t.button(
        ID_BTN_SAVE_RULES,
        Layout::toolbar_btn(ToolbarBtn::SaveRules),
        "Save Rules",
        true,
        state.dirty_rules,
    );
    t.button(
        ID_BTN_LOAD_RULES,
        Layout::toolbar_btn(ToolbarBtn::LoadRules),
        "Load Rules",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_JSON,
        Layout::toolbar_btn(ToolbarBtn::ExportJson),
        "Export Rules JSON",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_MD,
        Layout::toolbar_btn(ToolbarBtn::ExportMd),
        "Export Audit Markdown",
        true,
        false,
    );
    t.button(
        ID_BTN_EXPORT_CSV,
        Layout::toolbar_btn(ToolbarBtn::ExportCsv),
        "Export Audit CSV",
        true,
        false,
    );
    t.button(
        ID_BTN_FILTER,
        Layout::toolbar_btn(ToolbarBtn::CycleFilter),
        &format!("Filter: {}", state.filter_mode.label()),
        true,
        false,
    );
    t.button(
        ID_BTN_RESET_PRESETS,
        Layout::toolbar_btn(ToolbarBtn::ResetPresets),
        "Reset 5 Presets",
        true,
        false,
    );
    t.push(
        ID_BTN_THEME,
        Role::Button,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE,
        Layout::toolbar_btn(ToolbarBtn::ToggleTheme),
        &format!("Theme: {}", state.theme.label()),
        "",
    );

    // 2. Left Sidebar ScrollArea, CRUD & Scroll Controls
    let rules_scroll_val = format!(
        "{}/{} enabled (scroll {})",
        enabled_cnt,
        state.rules.len(),
        state.rule_scroll
    );
    t.push(
        ID_RULES_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        Layout::sidebar_header(),
        "Smart Rules List",
        &rules_scroll_val,
    );
    t.button(
        ID_BTN_RULE_ADD,
        Layout::rule_crud_btn(RuleCrudBtn::Add),
        "Add Rule",
        true,
        false,
    );
    t.button(
        ID_BTN_RULE_DUP,
        Layout::rule_crud_btn(RuleCrudBtn::Duplicate),
        "Duplicate Rule",
        !state.rules.is_empty(),
        false,
    );
    t.button(
        ID_BTN_RULE_UP,
        Layout::rule_crud_btn(RuleCrudBtn::MoveUp),
        "Move Rule Up",
        state.selected_rule > 0,
        false,
    );
    t.button(
        ID_BTN_RULE_DOWN,
        Layout::rule_crud_btn(RuleCrudBtn::MoveDown),
        "Move Rule Down",
        state.selected_rule + 1 < state.rules.len(),
        false,
    );
    t.button(
        ID_BTN_RULE_DEL,
        Layout::rule_crud_btn(RuleCrudBtn::Delete),
        "Delete Rule",
        state.rules.len() > 1,
        false,
    );
    let mut all_on_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if state.rules.iter().all(|r| r.enabled) {
        all_on_st |= ST_SELECTED;
    }
    t.push(
        ID_BTN_RULE_ENABLE_ALL,
        Role::Button,
        all_on_st,
        Layout::rule_crud_btn(RuleCrudBtn::EnableAll),
        "Toggle All Rules",
        "",
    );
    t.button(
        ID_BTN_RULE_SCROLL_UP,
        Layout::rule_crud_btn(RuleCrudBtn::ScrollUp),
        "Previous Rules Page",
        state.rule_scroll > 0,
        false,
    );
    t.button(
        ID_BTN_RULE_SCROLL_DOWN,
        Layout::rule_crud_btn(RuleCrudBtn::ScrollDown),
        "Next Rules Page",
        state.rule_scroll + MAX_VIS_RULES < state.rules.len(),
        false,
    );

    // 3. Visible Smart Rules (checkbox + selectable/adjustable list item per row, child of ID_RULES_SCROLL)
    let vis_rules = state
        .rules
        .len()
        .saturating_sub(state.rule_scroll)
        .min(MAX_VIS_RULES);
    for slot in 0..vis_rules {
        let idx = state.rule_scroll + slot;
        let r = &state.rules[idx];
        let mut chk_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_INVOKE;
        if r.enabled {
            chk_st |= ST_CHECKED;
        }
        t.push_child(
            ID_RULE_CHECK_BASE + slot as u32,
            ID_RULES_SCROLL,
            Role::Checkbox,
            chk_st,
            Layout::rule_checkbox_rect(slot),
            &format!("Enable {}", r.name),
            "",
        );
        let mut row_st =
            ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SELECT | CAP_INVOKE | CAP_ADJUST;
        if idx == state.selected_rule {
            row_st |= ST_SELECTED;
        }
        t.push_child(
            ID_RULE_ROW_BASE + slot as u32,
            ID_RULES_SCROLL,
            Role::ListItem,
            row_st,
            Layout::rule_select_rect(slot),
            &format!("#{} {}", idx + 1, r.name),
            &format!("{} -> {}", r.action.label(), r.dest_dir),
        );
    }

    // 4. Custom Rule Editor (22 interactive controls)
    let cur = state.selected_rule_ref();
    t.checkbox(
        ID_CHK_EDITOR_ENABLED,
        Layout::editor_enabled_checkbox(),
        "Rule Enabled",
        cur.map(|r| r.enabled).unwrap_or(false),
        cur.is_some(),
    );
    t.textbox(
        ID_INPUT_RULE_NAME,
        Layout::editor_field_rect(FocusField::RuleName),
        "Rule Name",
        state.field_value_text(FocusField::RuleName),
        state.focus == FocusField::RuleName,
    );
    t.textbox(
        ID_INPUT_WATCH_FOLDER,
        Layout::editor_field_rect(FocusField::WatchFolder),
        "Watch Folder",
        state.field_value_text(FocusField::WatchFolder),
        state.focus == FocusField::WatchFolder,
    );
    for (i, &preset) in WATCH_PRESETS.iter().enumerate() {
        t.button(
            ID_BTN_WATCH_PRESET_BASE + i as u32,
            Layout::watch_preset_btn(i),
            &format!("Watch Preset {preset}"),
            true,
            cur.map(|r| r.watch_folder == preset).unwrap_or(false),
        );
    }

    let cur_match = cur.map(|r| r.match_mode).unwrap_or(MatchMode::Extensions);
    t.button(
        ID_BTN_MATCH_EXT,
        Layout::match_mode_btn(MatchMode::Extensions),
        "Match Mode: Extensions",
        true,
        cur_match == MatchMode::Extensions,
    );
    t.button(
        ID_BTN_MATCH_PREFIX,
        Layout::match_mode_btn(MatchMode::Prefix),
        "Match Mode: Prefix",
        true,
        cur_match == MatchMode::Prefix,
    );
    t.button(
        ID_BTN_MATCH_CONTAINS,
        Layout::match_mode_btn(MatchMode::Contains),
        "Match Mode: Contains",
        true,
        cur_match == MatchMode::Contains,
    );
    t.button(
        ID_BTN_MATCH_GLOB,
        Layout::match_mode_btn(MatchMode::Glob),
        "Match Mode: Glob",
        true,
        cur_match == MatchMode::Glob,
    );

    t.textbox(
        ID_INPUT_MATCH_PATTERN,
        Layout::editor_field_rect(FocusField::MatchPattern),
        "Match Pattern",
        state.field_value_text(FocusField::MatchPattern),
        state.focus == FocusField::MatchPattern,
    );
    let mut min_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_ADJUST;
    if state.focus == FocusField::MinSizeKib {
        min_st |= ST_FOCUSED;
    }
    t.push(
        ID_INPUT_MIN_SIZE_KIB,
        Role::Textbox,
        min_st,
        Layout::editor_field_rect(FocusField::MinSizeKib),
        "Min Size KiB",
        state.field_value_text(FocusField::MinSizeKib),
    );
    let mut max_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_ADJUST;
    if state.focus == FocusField::MaxSizeKib {
        max_st |= ST_FOCUSED;
    }
    t.push(
        ID_INPUT_MAX_SIZE_KIB,
        Role::Textbox,
        max_st,
        Layout::editor_field_rect(FocusField::MaxSizeKib),
        "Max Size KiB",
        state.field_value_text(FocusField::MaxSizeKib),
    );

    let cur_act = cur.map(|r| r.action).unwrap_or(RuleAction::Move);
    t.button(
        ID_BTN_ACT_MOVE,
        Layout::action_mode_btn(RuleAction::Move),
        "Action: Move",
        true,
        cur_act == RuleAction::Move,
    );
    t.button(
        ID_BTN_ACT_COPY,
        Layout::action_mode_btn(RuleAction::Copy),
        "Action: Copy",
        true,
        cur_act == RuleAction::Copy,
    );
    t.button(
        ID_BTN_ACT_RENAME,
        Layout::action_mode_btn(RuleAction::RenamePattern),
        "Action: Rename Pattern",
        true,
        cur_act == RuleAction::RenamePattern,
    );
    t.button(
        ID_BTN_ACT_AUDIT,
        Layout::action_mode_btn(RuleAction::AuditOnly),
        "Action: Audit Only",
        true,
        cur_act == RuleAction::AuditOnly,
    );

    t.textbox(
        ID_INPUT_DEST_DIR,
        Layout::editor_field_rect(FocusField::DestDir),
        "Destination Folder",
        state.field_value_text(FocusField::DestDir),
        state.focus == FocusField::DestDir,
    );
    t.textbox(
        ID_INPUT_RENAME_PATTERN,
        Layout::editor_field_rect(FocusField::RenamePattern),
        "Rename Pattern",
        state.field_value_text(FocusField::RenamePattern),
        state.focus == FocusField::RenamePattern,
    );

    let cur_conf = cur
        .map(|r| r.conflict_policy)
        .unwrap_or(ConflictPolicy::NumberSuffix);
    t.button(
        ID_BTN_CONF_SKIP,
        Layout::conflict_policy_btn(ConflictPolicy::Skip),
        "Conflict Policy: Skip",
        true,
        cur_conf == ConflictPolicy::Skip,
    );
    t.button(
        ID_BTN_CONF_SUFFIX,
        Layout::conflict_policy_btn(ConflictPolicy::NumberSuffix),
        "Conflict Policy: Number Suffix",
        true,
        cur_conf == ConflictPolicy::NumberSuffix,
    );
    t.button(
        ID_BTN_CONF_OVERWRITE,
        Layout::conflict_policy_btn(ConflictPolicy::Overwrite),
        "Conflict Policy: Overwrite",
        true,
        cur_conf == ConflictPolicy::Overwrite,
    );

    // 5. Bottom-Right Preview / Execution / Rollback Table (tabs + scroll + ScrollArea + child rows)
    t.tab(
        ID_TAB_DRY_RUN,
        Layout::tab_btn(RightTab::DryRunDiff),
        &format!("Dry-Run Diff ({})", state.dry_run_plan.len()),
        state.right_tab == RightTab::DryRunDiff,
        false,
    );
    t.tab(
        ID_TAB_EXEC_LOG,
        Layout::tab_btn(RightTab::ExecutionLog),
        &format!("Execution Log ({})", state.exec_log.len()),
        state.right_tab == RightTab::ExecutionLog,
        false,
    );
    t.tab(
        ID_TAB_ROLLBACK,
        Layout::tab_btn(RightTab::RollbackJournal),
        &format!("Rollback ({})", state.rollback_journal.len()),
        state.right_tab == RightTab::RollbackJournal,
        false,
    );
    t.button(
        ID_BTN_TABLE_UP,
        Layout::table_scroll_up(),
        "Scroll Preview Up",
        state.table_scroll > 0,
        false,
    );
    t.button(
        ID_BTN_TABLE_DOWN,
        Layout::table_scroll_down(),
        "Scroll Preview Down",
        state.table_scroll + MAX_VIS_ROWS < state.active_table_len(),
        false,
    );

    let table_scroll_val = format!(
        "{} rows (scroll {})",
        state.active_table_len(),
        state.table_scroll
    );
    t.push(
        ID_TABLE_SCROLL,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        Layout::table_col_header(),
        "Preview Table",
        &table_scroll_val,
    );

    match state.right_tab {
        RightTab::RollbackJournal => {
            let vis = state
                .rollback_journal
                .len()
                .saturating_sub(state.table_scroll)
                .min(MAX_VIS_ROWS);
            for slot in 0..vis {
                let idx = state.table_scroll + slot;
                let rb = &state.rollback_journal[idx];
                t.list_item_in(
                    ID_TABLE_ROW_BASE + slot as u32,
                    ID_TABLE_SCROLL,
                    Layout::table_row_rect(slot),
                    &format!("Rollback #{}: {}", idx + 1, rb.rule_name),
                    &rb.summary,
                    state.selected_row == Some(idx),
                );
            }
        }
        RightTab::DryRunDiff | RightTab::ExecutionLog => {
            let indices = state.filtered_plan_indices();
            let src = if state.right_tab == RightTab::DryRunDiff {
                &state.dry_run_plan
            } else {
                &state.exec_log
            };
            let vis = indices
                .len()
                .saturating_sub(state.table_scroll)
                .min(MAX_VIS_ROWS);
            for slot in 0..vis {
                let list_idx = state.table_scroll + slot;
                let e = &src[indices[list_idx]];
                t.list_item_in(
                    ID_TABLE_ROW_BASE + slot as u32,
                    ID_TABLE_SCROLL,
                    Layout::table_row_rect(slot),
                    &format!("{} -> {}", e.source_path, e.target_path),
                    &format!(
                        "{} [{} / {}]",
                        e.rule_name,
                        e.status.as_str(),
                        e.conflict.badge()
                    ),
                    state.selected_row == Some(list_idx),
                );
            }
        }
    }

    // 6. Read-only Status & Guard Summary Labels (3 non-interactive labels)
    let (summary_text, safe_ok) = state.selected_rule_summary();
    t.label_val(
        ID_LBL_RULE_SUMMARY,
        Layout::editor_summary_strip(),
        if safe_ok { "Rule Preview" } else { "Security Guard" },
        &summary_text,
    );
    t.label_val(
        ID_LBL_STATUS,
        Layout::status_left_rect(),
        "Status",
        &state.status_msg,
    );
    t.label_val(
        ID_LBL_GUARD,
        Layout::status_right_rect(),
        "Safety Guard",
        &format!(
            "/home only | Rollback: {} ops",
            state.rollback_journal.len()
        ),
    );

    t
}

fn scroll_usize_arg(cur: usize, total: usize, page: usize, raw: &str) -> Option<usize> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let max_s = total.saturating_sub(page);
    if verb_eq(s, "up") {
        Some(cur.saturating_sub(1))
    } else if verb_eq(s, "down") {
        Some((cur + 1).min(max_s))
    } else if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        Some(cur.saturating_sub(page))
    } else if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        Some((cur + page).min(max_s))
    } else if verb_eq(s, "top") || verb_eq(s, "home") {
        Some(0)
    } else if verb_eq(s, "bottom") || verb_eq(s, "end") {
        Some(max_s)
    } else {
        parse_adjust_delta(s, cur as i32, 1, 0, max_s as i32).map(|v| v.max(0) as usize)
    }
}

fn parse_match_mode_arg(s: &str) -> Option<MatchMode> {
    match s.trim().to_ascii_lowercase().as_str() {
        "ext" | "extension" | "extensions" => Some(MatchMode::Extensions),
        "prefix" => Some(MatchMode::Prefix),
        "contains" | "substr" => Some(MatchMode::Contains),
        "glob" | "wildcard" => Some(MatchMode::Glob),
        _ => None,
    }
}

fn parse_action_arg(s: &str) -> Option<RuleAction> {
    match s.trim().to_ascii_lowercase().as_str() {
        "move" => Some(RuleAction::Move),
        "copy" => Some(RuleAction::Copy),
        "rename" | "rename_pattern" => Some(RuleAction::RenamePattern),
        "audit" | "audit_only" => Some(RuleAction::AuditOnly),
        _ => None,
    }
}

fn parse_conflict_arg(s: &str) -> Option<ConflictPolicy> {
    match s.trim().to_ascii_lowercase().as_str() {
        "skip" => Some(ConflictPolicy::Skip),
        "suffix" | "number" | "number_suffix" => Some(ConflictPolicy::NumberSuffix),
        "overwrite" | "replace" => Some(ConflictPolicy::Overwrite),
        _ => None,
    }
}

/// Execute a Semantic Control v3 command string against `RuleBoxState`.
pub fn execute_command(
    state: &mut RuleBoxState,
    raw: &str,
    fx: &mut SemanticEffects,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "scan") || verb_eq(verb, "dry_run") {
        fx.dry_run = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "scan", "dry_run", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "apply") {
        fx.apply_rules = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "apply", "rules", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") || verb_eq(verb, "rollback") {
        fx.undo_run = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "undo", "rollback", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "source") {
        let next = if args.is_empty() || verb_eq(args, "toggle") {
            match state.source_mode {
                SourceMode::LiveHome => SourceMode::SandboxDemo,
                SourceMode::SandboxDemo => SourceMode::LiveHome,
            }
        } else if verb_eq(args, "live") || verb_eq(args, "home") {
            SourceMode::LiveHome
        } else if verb_eq(args, "sandbox") || verb_eq(args, "demo") {
            SourceMode::SandboxDemo
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.source_mode = next;
        fx.dry_run = true;
        state.set_status(format!("Source Mode -> {}", state.source_mode.label()), false);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "source", state.source_mode.label(), "scan");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rule.select") {
        let target = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "id"))
            .or_else(|| parse_kv_arg(args, "name"))
            .unwrap_or(args);
        let Some(idx) = state.resolve_rule_index(target) else {
            return SemanticOutcome::NotFound;
        };
        state.select_rule(idx);
        state.focus = FocusField::None;
        let name = state
            .selected_rule_ref()
            .map(|r| r.name.clone())
            .unwrap_or_default();
        state.set_status(format!("Selected rule #{}: {}", idx + 1, name), false);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.select", &name, &format!("#{}", idx + 1));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rule.add") {
        state.add_new_rule();
        if !args.is_empty() {
            let nm = parse_kv_arg(args, "name").unwrap_or(args);
            state.set_field_value(FocusField::RuleName, nm);
        }
        fx.save_rules = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.add", "rule", &state.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rule.dup") || verb_eq(verb, "rule.duplicate") {
        state.duplicate_selected_rule();
        fx.save_rules = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.dup", "rule", &state.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rule.delete") {
        if state.delete_selected_rule() {
            fx.save_rules = true;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.delete", "rule", &state.status_msg);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "rule.enable") {
        let s = args.trim();
        if verb_eq(s, "all") {
            state.enable_all_rules();
            fx.save_rules = true;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.enable", "all", &state.status_msg);
            return SemanticOutcome::Ok;
        }
        let Some(cur) = state.selected_rule_ref().map(|r| r.enabled) else {
            return SemanticOutcome::NotFound;
        };
        let next = if s.is_empty() || verb_eq(s, "toggle") {
            !cur
        } else if verb_eq(s, "on") || verb_eq(s, "true") || s == "1" {
            true
        } else if verb_eq(s, "off") || verb_eq(s, "false") || s == "0" {
            false
        } else {
            return SemanticOutcome::Unsupported;
        };
        if next != cur {
            state.toggle_rule_enabled(state.selected_rule);
            fx.save_rules = true;
        }
        state.sem_log.log_cmd(
            0,
            LogActor::Agent,
            0,
            "rule.enable",
            if next { "on" } else { "off" },
            &state.status_msg,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rule.priority") {
        let s = args.trim();
        if verb_eq(s, "up") {
            state.move_selected_rule_up();
            fx.save_rules = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(s, "down") {
            state.move_selected_rule_down();
            fx.save_rules = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(s, "top") || verb_eq(s, "first") {
            state.move_selected_rule_to(0);
            fx.save_rules = true;
            return SemanticOutcome::Ok;
        }
        if verb_eq(s, "bottom") || verb_eq(s, "last") {
            let last = state.rules.len().saturating_sub(1);
            state.move_selected_rule_to(last);
            fx.save_rules = true;
            return SemanticOutcome::Ok;
        }
        if let Ok(n) = s.strip_prefix('#').unwrap_or(s).parse::<usize>() {
            if n >= 1 && n <= state.rules.len() {
                state.move_selected_rule_to(n - 1);
                fx.save_rules = true;
                return SemanticOutcome::Ok;
            }
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "rule.set") {
        if state.selected_rule_ref().is_none() {
            return SemanticOutcome::NotFound;
        }
        let mut applied_any = false;
        if let Some(v) = parse_kv_arg(args, "name") {
            state.set_field_value(FocusField::RuleName, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "watch") {
            state.set_field_value(FocusField::WatchFolder, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "match") {
            let Some(m) = parse_match_mode_arg(v) else {
                return SemanticOutcome::Unsupported;
            };
            if let Some(r) = state.selected_rule_mut() {
                r.match_mode = m;
                state.dirty_rules = true;
                applied_any = true;
            }
        }
        if let Some(v) = parse_kv_arg(args, "pattern") {
            state.set_field_value(FocusField::MatchPattern, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "min") {
            state.set_field_value(FocusField::MinSizeKib, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "max") {
            state.set_field_value(FocusField::MaxSizeKib, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "action") {
            let Some(a) = parse_action_arg(v) else {
                return SemanticOutcome::Unsupported;
            };
            if let Some(r) = state.selected_rule_mut() {
                r.action = a;
                state.dirty_rules = true;
                applied_any = true;
            }
        }
        if let Some(v) = parse_kv_arg(args, "dest") {
            state.set_field_value(FocusField::DestDir, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "rename") {
            state.set_field_value(FocusField::RenamePattern, v);
            applied_any = true;
        }
        if let Some(v) = parse_kv_arg(args, "conflict") {
            let Some(c) = parse_conflict_arg(v) else {
                return SemanticOutcome::Unsupported;
            };
            if let Some(r) = state.selected_rule_mut() {
                r.conflict_policy = c;
                state.dirty_rules = true;
                applied_any = true;
            }
        }
        if let Some(v) = parse_kv_arg(args, "tag") {
            if let Some(r) = state.selected_rule_mut() {
                r.tag = String::from(v);
                state.dirty_rules = true;
                applied_any = true;
            }
        }
        if !applied_any {
            return SemanticOutcome::Unsupported;
        }
        fx.save_rules = true;
        let (summary, safe_ok) = state.selected_rule_summary();
        state.set_status(format!("Rule updated: {summary}"), !safe_ok);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.set", "editor", args);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "rule.test") {
        let Some(rule) = state.selected_rule_ref().cloned() else {
            return SemanticOutcome::NotFound;
        };
        let fname = parse_kv_arg(args, "file")
            .or_else(|| args.split_whitespace().next())
            .unwrap_or("");
        if fname.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        let size = parse_kv_arg(args, "size")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(2048);
        let entry = DiskEntry {
            name: String::from(fname),
            is_dir: false,
            size,
        };
        let matched = rule_matches_entry(&rule, &entry);
        let msg = if matched {
            match expand_rename_pattern(&rule.rename_pattern, fname, 1) {
                Ok(out) => format!(
                    "Test MATCH '{}': {} -> {}/{}",
                    rule.name, fname, rule.dest_dir, out
                ),
                Err(err) => format!("Test BLOCKED '{}': {err}", rule.name),
            }
        } else {
            format!("Test NO MATCH '{}': '{}' ({}B)", rule.name, fname, size)
        };
        state.set_status(msg, false);
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "rule.test", fname, &state.status_msg);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "watch.preset") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let Some(&preset) = WATCH_PRESETS.get(idx) else {
            return SemanticOutcome::NotFound;
        };
        state.set_field_value(FocusField::WatchFolder, preset);
        fx.save_rules = true;
        state.set_status(format!("Watch folder set to {preset}"), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tab") {
        let next = if verb_eq(args, "diff") || verb_eq(args, "dry_run") {
            RightTab::DryRunDiff
        } else if verb_eq(args, "log") || verb_eq(args, "exec") {
            RightTab::ExecutionLog
        } else if verb_eq(args, "rollback") || verb_eq(args, "undo") {
            RightTab::RollbackJournal
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.right_tab = next;
        state.table_scroll = 0;
        state.selected_row = None;
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "filter") {
        let next = if args.is_empty() || verb_eq(args, "next") {
            state.filter_mode.next()
        } else if verb_eq(args, "all") {
            FilterMode::All
        } else if verb_eq(args, "matched") || verb_eq(args, "actionable") {
            FilterMode::Actionable
        } else if verb_eq(args, "alerts") || verb_eq(args, "blocked") {
            FilterMode::BlockedOrConflict
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.filter_mode = next;
        state.table_scroll = 0;
        state.set_status(format!("Filter -> {}", state.filter_mode.label()), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "scroll") {
        let (target, dir) = parse_command_line(args);
        if verb_eq(target, "rules") || verb_eq(target, "sidebar") {
            let Some(next) = scroll_usize_arg(state.rule_scroll, state.rules.len(), MAX_VIS_RULES, dir) else {
                return SemanticOutcome::Unsupported;
            };
            state.rule_scroll = next;
            state.set_status(format!("Rules scroll {}", state.rule_scroll), false);
            return SemanticOutcome::Ok;
        }
        if verb_eq(target, "table") || verb_eq(target, "preview") {
            let Some(next) = scroll_usize_arg(state.table_scroll, state.active_table_len(), MAX_VIS_ROWS, dir) else {
                return SemanticOutcome::Unsupported;
            };
            state.table_scroll = next;
            state.set_status(format!("Table scroll {}", state.table_scroll), false);
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "save") {
        fx.save_rules = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "save", "rules.json", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        fx.load_rules = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "load", "rules.json", "requested");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        if verb_eq(args, "json") {
            fx.export_json = true;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "export", "json", "requested");
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "md") || verb_eq(args, "markdown") {
            fx.export_md = true;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "export", "md", "requested");
            return SemanticOutcome::Ok;
        }
        if verb_eq(args, "csv") {
            fx.export_csv = true;
            state.sem_log.log_cmd(0, LogActor::Agent, 0, "export", "csv", "requested");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "presets.reset") || verb_eq(verb, "reset") {
        state.reset_curated_presets();
        fx.save_rules = true;
        state.sem_log.log_cmd(0, LogActor::Agent, 0, "presets.reset", "rules", "5 curated rules");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "theme") {
        let next = if args.is_empty() || verb_eq(args, "toggle") {
            state.theme.toggle()
        } else if verb_eq(args, "dark") {
            ThemeMode::DarkSlate
        } else if verb_eq(args, "light") {
            ThemeMode::LightPaper
        } else {
            return SemanticOutcome::Unsupported;
        };
        state.theme = next;
        state.set_status(format!("Theme -> {}", state.theme.label()), false);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "help") {
        state.set_status(
            format!(
                "Commands ({}): scan, apply, undo, source, rule.select/add/dup/delete/enable/priority/set/test, tab, filter, scroll, save, load, export, status",
                COMMANDS.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        let tree = build_semantic_tree(state);
        state.set_status(
            format!(
                "Schema v3: {} cmds, {} nodes, {}B",
                COMMANDS.len(),
                tree.len(),
                json.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let enabled = state.rules.iter().filter(|r| r.enabled).count();
        state.set_status(
            format!(
                "RuleBox: {}/{} rules enabled | {} | {} planned | {} rollback | /home guard ON",
                enabled,
                state.rules.len(),
                state.source_mode.label(),
                state.dry_run_plan.len(),
                state.rollback_journal.len()
            ),
            false,
        );
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

pub fn handle_semantic_act(
    state: &mut RuleBoxState,
    node_id: u32,
    action: SemanticAction<'_>,
    fx: &mut SemanticEffects,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        // Root Command/Action Controller (`NID_APP_CTL = 1`) — supports Command AND SetValue fallback!
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, cmd, fx)
            }
            SemanticAction::Invoke => execute_command(state, "status", fx),
            SemanticAction::Focus => {
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Toolbar buttons
        ID_BTN_DRY_RUN if is_click => {
            fx.dry_run = true;
            SemanticOutcome::Ok
        }
        ID_BTN_APPLY if is_click => {
            fx.apply_rules = true;
            SemanticOutcome::Ok
        }
        ID_BTN_UNDO_RUN if is_click => {
            fx.undo_run = true;
            SemanticOutcome::Ok
        }
        ID_BTN_SOURCE_MODE if is_toggle || matches!(action, SemanticAction::Select) => {
            state.source_mode = match state.source_mode {
                SourceMode::LiveHome => SourceMode::SandboxDemo,
                SourceMode::SandboxDemo => SourceMode::LiveHome,
            };
            fx.dry_run = true;
            SemanticOutcome::Ok
        }
        ID_BTN_SAVE_RULES if is_click => {
            fx.save_rules = true;
            SemanticOutcome::Ok
        }
        ID_BTN_LOAD_RULES if is_click => {
            fx.load_rules = true;
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_JSON if is_click => {
            fx.export_json = true;
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_MD if is_click => {
            fx.export_md = true;
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_CSV if is_click => {
            fx.export_csv = true;
            SemanticOutcome::Ok
        }
        ID_BTN_FILTER if is_click => {
            state.filter_mode = state.filter_mode.next();
            state.table_scroll = 0;
            SemanticOutcome::Ok
        }
        ID_BTN_RESET_PRESETS if is_click => {
            state.reset_curated_presets();
            SemanticOutcome::Ok
        }
        ID_BTN_THEME if is_toggle || matches!(action, SemanticAction::Select) => {
            state.theme = state.theme.toggle();
            SemanticOutcome::Ok
        }

        // Sidebar ScrollArea & CRUD
        ID_RULES_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let Some(next) = scroll_usize_arg(state.rule_scroll, state.rules.len(), MAX_VIS_RULES, arg) else {
                    return SemanticOutcome::Unsupported;
                };
                state.rule_scroll = next;
                state.set_status(format!("Rules scroll {}", state.rule_scroll), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_RULE_ADD if is_click => {
            state.add_new_rule();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_DUP if is_click => {
            state.duplicate_selected_rule();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_UP if is_click => {
            state.move_selected_rule_up();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_DOWN if is_click => {
            state.move_selected_rule_down();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_DEL if is_click => {
            state.delete_selected_rule();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_ENABLE_ALL if is_toggle || matches!(action, SemanticAction::Select) => {
            state.enable_all_rules();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_SCROLL_UP if is_click => {
            state.scroll_rules(-1);
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_SCROLL_DOWN if is_click => {
            state.scroll_rules(1);
            SemanticOutcome::Ok
        }

        // Sidebar rule checkboxes
        id if (ID_RULE_CHECK_BASE..ID_RULE_CHECK_BASE + MAX_VIS_RULES as u32).contains(&id) => {
            let slot = (id - ID_RULE_CHECK_BASE) as usize;
            let idx = state.rule_scroll + slot;
            if idx >= state.rules.len() {
                return SemanticOutcome::NotFound;
            }
            if is_toggle {
                state.toggle_rule_enabled(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        // Sidebar rule select/priority-adjust rows
        id if (ID_RULE_ROW_BASE..ID_RULE_ROW_BASE + MAX_VIS_RULES as u32).contains(&id) => {
            let slot = (id - ID_RULE_ROW_BASE) as usize;
            let idx = state.rule_scroll + slot;
            if idx >= state.rules.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.select_rule(idx);
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg) => {
                    state.select_rule(idx);
                    let s = arg.trim();
                    if verb_eq(s, "up") || verb_eq(s, "dec") || s.starts_with('-') {
                        state.move_selected_rule_up();
                        SemanticOutcome::Ok
                    } else if verb_eq(s, "down") || verb_eq(s, "inc") || s.starts_with('+') {
                        state.move_selected_rule_down();
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Rule Editor controls
        ID_CHK_EDITOR_ENABLED => {
            if state.selected_rule_ref().is_none() {
                return SemanticOutcome::NotFound;
            }
            if is_toggle {
                state.toggle_rule_enabled(state.selected_rule);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        }
        ID_INPUT_RULE_NAME
        | ID_INPUT_WATCH_FOLDER
        | ID_INPUT_MATCH_PATTERN
        | ID_INPUT_MIN_SIZE_KIB
        | ID_INPUT_MAX_SIZE_KIB
        | ID_INPUT_DEST_DIR
        | ID_INPUT_RENAME_PATTERN => {
            let field = match node_id {
                ID_INPUT_RULE_NAME => FocusField::RuleName,
                ID_INPUT_WATCH_FOLDER => FocusField::WatchFolder,
                ID_INPUT_MATCH_PATTERN => FocusField::MatchPattern,
                ID_INPUT_MIN_SIZE_KIB => FocusField::MinSizeKib,
                ID_INPUT_MAX_SIZE_KIB => FocusField::MaxSizeKib,
                ID_INPUT_DEST_DIR => FocusField::DestDir,
                _ => FocusField::RenamePattern,
            };
            match action {
                SemanticAction::SetValue(val) => {
                    state.focus = field;
                    state.set_field_value(field, val);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                    state.focus = field;
                    SemanticOutcome::Ok
                }
                SemanticAction::Adjust(arg)
                    if matches!(field, FocusField::MinSizeKib | FocusField::MaxSizeKib) =>
                {
                    let cur = state
                        .selected_rule_ref()
                        .map(|r| {
                            if field == FocusField::MinSizeKib {
                                r.min_size_kib
                            } else {
                                r.max_size_kib
                            }
                        })
                        .unwrap_or(0)
                        .min(i32::MAX as u64) as i32;
                    let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 1_048_576) else {
                        return SemanticOutcome::Unsupported;
                    };
                    state.focus = field;
                    state.set_field_value(field, &format!("{next}"));
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        id if (ID_BTN_WATCH_PRESET_BASE..ID_BTN_WATCH_PRESET_BASE + WATCH_PRESETS.len() as u32)
            .contains(&id) =>
        {
            if !is_click {
                return SemanticOutcome::Unsupported;
            }
            let i = (id - ID_BTN_WATCH_PRESET_BASE) as usize;
            if let Some(&preset) = WATCH_PRESETS.get(i) {
                state.set_field_value(FocusField::WatchFolder, preset);
                state.set_status(format!("Watch folder set to {preset}"), false);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        ID_BTN_MATCH_EXT | ID_BTN_MATCH_PREFIX | ID_BTN_MATCH_CONTAINS | ID_BTN_MATCH_GLOB => {
            if !is_click {
                return SemanticOutcome::Unsupported;
            }
            let mode = match node_id {
                ID_BTN_MATCH_EXT => MatchMode::Extensions,
                ID_BTN_MATCH_PREFIX => MatchMode::Prefix,
                ID_BTN_MATCH_CONTAINS => MatchMode::Contains,
                _ => MatchMode::Glob,
            };
            if let Some(r) = state.selected_rule_mut() {
                r.match_mode = mode;
                state.dirty_rules = true;
                state.set_status(format!("Match mode -> {}", mode.label()), false);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        ID_BTN_ACT_MOVE | ID_BTN_ACT_COPY | ID_BTN_ACT_RENAME | ID_BTN_ACT_AUDIT => {
            if !is_click {
                return SemanticOutcome::Unsupported;
            }
            let act = match node_id {
                ID_BTN_ACT_MOVE => RuleAction::Move,
                ID_BTN_ACT_COPY => RuleAction::Copy,
                ID_BTN_ACT_RENAME => RuleAction::RenamePattern,
                _ => RuleAction::AuditOnly,
            };
            if let Some(r) = state.selected_rule_mut() {
                r.action = act;
                state.dirty_rules = true;
                state.set_status(format!("Rule action -> {}", act.label()), false);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        ID_BTN_CONF_SKIP | ID_BTN_CONF_SUFFIX | ID_BTN_CONF_OVERWRITE => {
            if !is_click {
                return SemanticOutcome::Unsupported;
            }
            let pol = match node_id {
                ID_BTN_CONF_SKIP => ConflictPolicy::Skip,
                ID_BTN_CONF_SUFFIX => ConflictPolicy::NumberSuffix,
                _ => ConflictPolicy::Overwrite,
            };
            if let Some(r) = state.selected_rule_mut() {
                r.conflict_policy = pol;
                state.dirty_rules = true;
                state.set_status(format!("Conflict policy -> {}", pol.label()), false);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        ID_TAB_DRY_RUN | ID_TAB_EXEC_LOG | ID_TAB_ROLLBACK => match action {
            SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                state.right_tab = match node_id {
                    ID_TAB_DRY_RUN => RightTab::DryRunDiff,
                    ID_TAB_EXEC_LOG => RightTab::ExecutionLog,
                    _ => RightTab::RollbackJournal,
                };
                state.table_scroll = 0;
                state.selected_row = None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        ID_BTN_TABLE_UP if is_click => {
            state.scroll_table(-1);
            SemanticOutcome::Ok
        }
        ID_BTN_TABLE_DOWN if is_click => {
            state.scroll_table(1);
            SemanticOutcome::Ok
        }
        ID_TABLE_SCROLL => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                let Some(next) = scroll_usize_arg(
                    state.table_scroll,
                    state.active_table_len(),
                    MAX_VIS_ROWS,
                    arg,
                ) else {
                    return SemanticOutcome::Unsupported;
                };
                state.table_scroll = next;
                state.set_status(format!("Table scroll {}", state.table_scroll), false);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                state.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (ID_TABLE_ROW_BASE..ID_TABLE_ROW_BASE + MAX_VIS_ROWS as u32).contains(&id) => {
            let slot = (id - ID_TABLE_ROW_BASE) as usize;
            let row_idx = state.table_scroll + slot;
            if row_idx >= state.active_table_len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Invoke | SemanticAction::Focus => {
                    state.selected_row = Some(row_idx);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        // Known static / unsupported action on valid node IDs
        ID_BTN_DRY_RUN..=ID_BTN_RULE_SCROLL_DOWN
        | ID_BTN_TABLE_UP
        | ID_BTN_TABLE_DOWN
        | ID_LBL_RULE_SUMMARY..=ID_LBL_GUARD => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
