//! OS-Native Semantic UI tree builder and `OP_SEMANTIC_ACT` dispatcher for RuleBox.
//!
//! Compiles identically on host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).
//! Exposes 55–70 labeled interactive controls (strictly >= 45 and <= MAX_NODES = 96).

use alloc::format;
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};

use crate::engine::{
    FocusField, Layout, RuleBoxState, RuleCrudBtn, ToolbarBtn, MAX_VIS_ROWS, MAX_VIS_RULES,
    WATCH_PRESETS,
};
use crate::model::{ConflictPolicy, MatchMode, RightTab, RuleAction, SourceMode};

// ===========================================================================
// Stable Semantic Node IDs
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

// Left Sidebar Visible Rules (30..=36 checkboxes, 40..=46 select items)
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

// Bottom-Right Preview / Log / Rollback Panel (72..=86)
pub const ID_TAB_DRY_RUN: u32 = 72;
pub const ID_TAB_EXEC_LOG: u32 = 73;
pub const ID_TAB_ROLLBACK: u32 = 74;
pub const ID_BTN_TABLE_UP: u32 = 75;
pub const ID_BTN_TABLE_DOWN: u32 = 76;
pub const ID_TABLE_ROW_BASE: u32 = 80; // 80..=86

// Read-Only Status / Guard Labels (90..=92)
pub const ID_LBL_RULE_SUMMARY: u32 = 90;
pub const ID_LBL_STATUS: u32 = 91;
pub const ID_LBL_GUARD: u32 = 92;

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

pub fn build_semantic_tree(state: &RuleBoxState) -> SemanticTree {
    let mut t = SemanticTree::new();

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
    t.button(
        ID_BTN_SOURCE_MODE,
        Layout::toolbar_btn(ToolbarBtn::ToggleSource),
        &format!("Source Mode: {}", state.source_mode.label()),
        true,
        state.source_mode == SourceMode::SandboxDemo,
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
    t.button(
        ID_BTN_THEME,
        Layout::toolbar_btn(ToolbarBtn::ToggleTheme),
        &format!("Theme: {}", state.theme.label()),
        true,
        false,
    );

    // 2. Left Sidebar CRUD & Scroll (8 interactive buttons)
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
    t.button(
        ID_BTN_RULE_ENABLE_ALL,
        Layout::rule_crud_btn(RuleCrudBtn::EnableAll),
        "Toggle All Rules",
        true,
        state.rules.iter().all(|r| r.enabled),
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

    // 3. Visible Smart Rules (checkbox + selectable list item per row)
    let vis_rules = state
        .rules
        .len()
        .saturating_sub(state.rule_scroll)
        .min(MAX_VIS_RULES);
    for slot in 0..vis_rules {
        let idx = state.rule_scroll + slot;
        let r = &state.rules[idx];
        t.checkbox(
            ID_RULE_CHECK_BASE + slot as u32,
            Layout::rule_checkbox_rect(slot),
            &format!("Enable {}", r.name),
            r.enabled,
            true,
        );
        t.list_item(
            ID_RULE_ROW_BASE + slot as u32,
            Layout::rule_select_rect(slot),
            &format!("#{} {}", idx + 1, r.name),
            &format!("{} -> {}", r.action.label(), r.dest_dir),
            idx == state.selected_rule,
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
    t.textbox(
        ID_INPUT_MIN_SIZE_KIB,
        Layout::editor_field_rect(FocusField::MinSizeKib),
        "Min Size KiB",
        state.field_value_text(FocusField::MinSizeKib),
        state.focus == FocusField::MinSizeKib,
    );
    t.textbox(
        ID_INPUT_MAX_SIZE_KIB,
        Layout::editor_field_rect(FocusField::MaxSizeKib),
        "Max Size KiB",
        state.field_value_text(FocusField::MaxSizeKib),
        state.focus == FocusField::MaxSizeKib,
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

    // 5. Bottom-Right Preview / Execution / Rollback Table (tabs + scroll + rows)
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
                t.list_item(
                    ID_TABLE_ROW_BASE + slot as u32,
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
                t.list_item(
                    ID_TABLE_ROW_BASE + slot as u32,
                    Layout::table_row_rect(slot),
                    &format!("{} -> {}", e.source_path, e.target_path),
                    &format!("{} [{} / {}]", e.rule_name, e.status.as_str(), e.conflict.badge()),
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

pub fn handle_semantic_act(
    state: &mut RuleBoxState,
    node_id: u32,
    action: SemanticAction<'_>,
    fx: &mut SemanticEffects,
) -> SemanticOutcome {
    match node_id {
        ID_BTN_DRY_RUN => {
            fx.dry_run = true;
            SemanticOutcome::Ok
        }
        ID_BTN_APPLY => {
            fx.apply_rules = true;
            SemanticOutcome::Ok
        }
        ID_BTN_UNDO_RUN => {
            fx.undo_run = true;
            SemanticOutcome::Ok
        }
        ID_BTN_SOURCE_MODE => {
            state.source_mode = match state.source_mode {
                SourceMode::LiveHome => SourceMode::SandboxDemo,
                SourceMode::SandboxDemo => SourceMode::LiveHome,
            };
            fx.dry_run = true;
            SemanticOutcome::Ok
        }
        ID_BTN_SAVE_RULES => {
            fx.save_rules = true;
            SemanticOutcome::Ok
        }
        ID_BTN_LOAD_RULES => {
            fx.load_rules = true;
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_JSON => {
            fx.export_json = true;
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_MD => {
            fx.export_md = true;
            SemanticOutcome::Ok
        }
        ID_BTN_EXPORT_CSV => {
            fx.export_csv = true;
            SemanticOutcome::Ok
        }
        ID_BTN_FILTER => {
            state.filter_mode = state.filter_mode.next();
            state.table_scroll = 0;
            SemanticOutcome::Ok
        }
        ID_BTN_RESET_PRESETS => {
            state.reset_curated_presets();
            SemanticOutcome::Ok
        }
        ID_BTN_THEME => {
            state.theme = state.theme.toggle();
            SemanticOutcome::Ok
        }

        // Sidebar CRUD
        ID_BTN_RULE_ADD => {
            state.add_new_rule();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_DUP => {
            state.duplicate_selected_rule();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_UP => {
            state.move_selected_rule_up();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_DOWN => {
            state.move_selected_rule_down();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_DEL => {
            state.delete_selected_rule();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_ENABLE_ALL => {
            state.enable_all_rules();
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_SCROLL_UP => {
            state.scroll_rules(-1);
            SemanticOutcome::Ok
        }
        ID_BTN_RULE_SCROLL_DOWN => {
            state.scroll_rules(1);
            SemanticOutcome::Ok
        }

        // Sidebar rule checkboxes
        id if (ID_RULE_CHECK_BASE..ID_RULE_CHECK_BASE + MAX_VIS_RULES as u32).contains(&id) => {
            let slot = (id - ID_RULE_CHECK_BASE) as usize;
            let idx = state.rule_scroll + slot;
            if state.toggle_rule_enabled(idx) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        // Sidebar rule select rows
        id if (ID_RULE_ROW_BASE..ID_RULE_ROW_BASE + MAX_VIS_RULES as u32).contains(&id) => {
            let slot = (id - ID_RULE_ROW_BASE) as usize;
            let idx = state.rule_scroll + slot;
            if idx < state.rules.len() {
                state.select_rule(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }

        // Rule Editor controls
        ID_CHK_EDITOR_ENABLED => {
            if state.toggle_rule_enabled(state.selected_rule) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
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
                SemanticAction::Toggle => SemanticOutcome::Unsupported,
            }
        }

        id if (ID_BTN_WATCH_PRESET_BASE..ID_BTN_WATCH_PRESET_BASE + WATCH_PRESETS.len() as u32)
            .contains(&id) =>
        {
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

        ID_TAB_DRY_RUN => {
            state.right_tab = RightTab::DryRunDiff;
            state.table_scroll = 0;
            state.selected_row = None;
            SemanticOutcome::Ok
        }
        ID_TAB_EXEC_LOG => {
            state.right_tab = RightTab::ExecutionLog;
            state.table_scroll = 0;
            state.selected_row = None;
            SemanticOutcome::Ok
        }
        ID_TAB_ROLLBACK => {
            state.right_tab = RightTab::RollbackJournal;
            state.table_scroll = 0;
            state.selected_row = None;
            SemanticOutcome::Ok
        }
        ID_BTN_TABLE_UP => {
            state.scroll_table(-1);
            SemanticOutcome::Ok
        }
        ID_BTN_TABLE_DOWN => {
            state.scroll_table(1);
            SemanticOutcome::Ok
        }
        id if (ID_TABLE_ROW_BASE..ID_TABLE_ROW_BASE + MAX_VIS_ROWS as u32).contains(&id) => {
            let slot = (id - ID_TABLE_ROW_BASE) as usize;
            let row_idx = state.table_scroll + slot;
            if row_idx < state.active_table_len() {
                state.selected_row = Some(row_idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        _ => SemanticOutcome::NotFound,
    }
}
