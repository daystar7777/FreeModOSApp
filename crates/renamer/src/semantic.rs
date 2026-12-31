//! OS-Native Semantic Control v3 tree builder, declarative command schema, and
//! `OP_SEMANTIC_ACT` router for Batch Renamer.
//! Compiles on BOTH host (`cargo test`) and bare-metal FreeModOS (`x86_64-unknown-none`).

use crate::{
    engine::{ApplyScope, CaseMode, NumberPos, PresetKind, SAMPLES_DIR},
    layout::{self, Hit, InputField, VISIBLE_ROWS},
    state::{now_ms, AppState, RenamerBackend, StatusTone},
};
use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, sanitize_utf8, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_INVOKE, CAP_SELECT, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};

pub use app_semantic::NID_APP_CTL;

// Stable OS-native Semantic UI v3 node IDs (NID_APP_CTL = 1 reserved; max 57 active nodes).
// 10..29: Navigation, presets, filter tabs, sort
pub const NID_NAV_SAMPLES: u32 = 10;
pub const NID_NAV_HOME: u32 = 11;
pub const NID_NAV_UP: u32 = 12;
pub const NID_BTN_REFRESH: u32 = 13;
pub const NID_BTN_RESET_LAB: u32 = 14;
pub const NID_PRESET_PHOTO_WEB: u32 = 20;
pub const NID_PRESET_NUMBERED: u32 = 21;
pub const NID_PRESET_DRAFT_FINAL: u32 = 22;
pub const NID_PRESET_CLEAR: u32 = 23;
pub const NID_FILTER_ALL: u32 = 24;
pub const NID_FILTER_CHANGED: u32 = 25;
pub const NID_BTN_SORT: u32 = 26;

// 30..59: Checkboxes, rule mode buttons, steppers, primary action buttons
pub const NID_CHK_MATCH_CASE: u32 = 30;
pub const NID_CHK_WILDCARDS: u32 = 31;
pub const NID_CHK_INCLUDE_DIRS: u32 = 32;
pub const NID_CHK_SELECT_ALL: u32 = 33;
pub const NID_CASE_KEEP: u32 = 34;
pub const NID_CASE_LOWER: u32 = 35;
pub const NID_CASE_UPPER: u32 = 36;
pub const NID_CASE_TITLE: u32 = 37;
pub const NID_CASE_SNAKE: u32 = 38;
pub const NID_CASE_KEBAB: u32 = 39;
pub const NID_SCOPE_STEM: u32 = 40;
pub const NID_SCOPE_FULL: u32 = 41;
pub const NID_SCOPE_EXT: u32 = 42;
pub const NID_NUM_OFF: u32 = 43;
pub const NID_NUM_PREFIX: u32 = 44;
pub const NID_NUM_SUFFIX: u32 = 45;
pub const NID_NUM_START_DEC: u32 = 46;
pub const NID_NUM_START_INC: u32 = 47;
pub const NID_NUM_PAD_DEC: u32 = 48;
pub const NID_NUM_PAD_INC: u32 = 49;
pub const NID_BTN_UNDO: u32 = 50;
pub const NID_BTN_APPLY: u32 = 51;

// 60..79: Textboxes / inputs
pub const NID_INPUT_PATH: u32 = 60;
pub const NID_INPUT_FIND: u32 = 61;
pub const NID_INPUT_REPLACE: u32 = 62;
pub const NID_INPUT_PREFIX: u32 = 63;
pub const NID_INPUT_SUFFIX: u32 = 64;

// 80..91: Visible preview table rows (VISIBLE_ROWS = 12 slots, parent = NID_LIST_PREVIEW)
pub const NID_ROW_BASE: u32 = 80;
pub const NID_ROW_END: u32 = NID_ROW_BASE + VISIBLE_ROWS as u32 - 1;

// 120..129: Sliders, scroll area, output summary, inspector, and status readouts
pub const NID_LBL_SUMMARY: u32 = 120;
pub const NID_SLIDER_NUM_START: u32 = 121;
pub const NID_SLIDER_NUM_PAD: u32 = 122;
pub const NID_LIST_PREVIEW: u32 = 123;
pub const NID_LBL_INSPECTOR: u32 = 124;
pub const NID_LBL_STATUS: u32 = 125;
pub const NID_PANEL_RULES: u32 = 126;

/// Declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "cd",
        args: "<path|samples|home|up>",
        summary: "Navigate directory inside /home",
    },
    CommandSpec {
        verb: "refresh",
        args: "",
        summary: "Reload active directory listing",
    },
    CommandSpec {
        verb: "reset_lab",
        args: "",
        summary: "Restore 10 fresh Sample Lab files",
    },
    CommandSpec {
        verb: "preset",
        args: "<photo_web|numbered|draft_final|clear>",
        summary: "Apply a built-in rename preset",
    },
    CommandSpec {
        verb: "find",
        args: "[TEXT]",
        summary: "Set or clear Find pattern",
    },
    CommandSpec {
        verb: "replace",
        args: "[TEXT]",
        summary: "Set or clear Replace text",
    },
    CommandSpec {
        verb: "prefix",
        args: "[TEXT]",
        summary: "Set or clear filename prefix",
    },
    CommandSpec {
        verb: "suffix",
        args: "[TEXT]",
        summary: "Set or clear filename suffix",
    },
    CommandSpec {
        verb: "match_case",
        args: "<on|off|toggle>",
        summary: "Set case-sensitive find matching",
    },
    CommandSpec {
        verb: "wildcards",
        args: "<on|off|toggle>",
        summary: "Set * and ? wildcard capture mode",
    },
    CommandSpec {
        verb: "case",
        args: "<keep|lower|upper|title|snake|kebab>",
        summary: "Set case transformation mode",
    },
    CommandSpec {
        verb: "scope",
        args: "<stem|full|ext>",
        summary: "Set rename application scope",
    },
    CommandSpec {
        verb: "index",
        args: "<off|prefix|suffix>",
        summary: "Set sequential numbering position",
    },
    CommandSpec {
        verb: "index.start",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust numbering start index",
    },
    CommandSpec {
        verb: "index.pad",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust numbering zero-pad width",
    },
    CommandSpec {
        verb: "index.step",
        args: "<+N|-N|=N|inc|dec|min|max>",
        summary: "Adjust numbering increment step",
    },
    CommandSpec {
        verb: "index.sep",
        args: "[TEXT]",
        summary: "Set numbering separator text",
    },
    CommandSpec {
        verb: "include_dirs",
        args: "<on|off|toggle>",
        summary: "Include folders in batch rename",
    },
    CommandSpec {
        verb: "filter",
        args: "<all|changed>",
        summary: "Filter preview to all or changed",
    },
    CommandSpec {
        verb: "sort",
        args: "<asc|desc|toggle>",
        summary: "Sort items A-Z or Z-A",
    },
    CommandSpec {
        verb: "select_all",
        args: "<on|off|toggle>",
        summary: "Select, clear, or toggle all items",
    },
    CommandSpec {
        verb: "row.select",
        args: "<idx>",
        summary: "Focus visible preview row by index",
    },
    CommandSpec {
        verb: "row.toggle",
        args: "<idx>",
        summary: "Check or uncheck row by index",
    },
    CommandSpec {
        verb: "row.activate",
        args: "<idx>",
        summary: "Open folder or toggle file at index",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N|=N>",
        summary: "Scroll live preview table",
    },
    CommandSpec {
        verb: "apply",
        args: "",
        summary: "Execute atomic two-phase rename",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo most recent rename batch",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available commands in status",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema metrics",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh directory and preview status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for Batch Renamer.
pub fn schema_json(state: &AppState) -> String {
    let tree = build_semantic_tree(state);
    format_schema_json("renamer", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

/// Map a UI `Hit` target to `(node_id, label)` for human interaction logging.
pub fn hit_node_info(hit: Hit) -> (u32, &'static str) {
    match hit {
        Hit::NavSamples => (NID_NAV_SAMPLES, "Samples"),
        Hit::NavHome => (NID_NAV_HOME, "/home"),
        Hit::NavUp => (NID_NAV_UP, "Up Directory"),
        Hit::Input(InputField::Path) => (NID_INPUT_PATH, "Directory Path"),
        Hit::Input(InputField::Find) => (NID_INPUT_FIND, "Find"),
        Hit::Input(InputField::Replace) => (NID_INPUT_REPLACE, "Replace With"),
        Hit::Input(InputField::Prefix) => (NID_INPUT_PREFIX, "Prefix"),
        Hit::Input(InputField::Suffix) => (NID_INPUT_SUFFIX, "Suffix"),
        Hit::BtnRefresh => (NID_BTN_REFRESH, "Refresh"),
        Hit::BtnResetLab => (NID_BTN_RESET_LAB, "Reset Lab"),
        Hit::Preset(PresetKind::PhotoWeb) => (NID_PRESET_PHOTO_WEB, "Preset: Photo & Web"),
        Hit::Preset(PresetKind::Numbered) => (NID_PRESET_NUMBERED, "Preset: Numbered 001"),
        Hit::Preset(PresetKind::DraftFinal) => (NID_PRESET_DRAFT_FINAL, "Preset: Draft -> Final"),
        Hit::Preset(PresetKind::Clear) => (NID_PRESET_CLEAR, "Preset: Clear Rules"),
        Hit::ToggleMatchCase => (NID_CHK_MATCH_CASE, "Match case"),
        Hit::ToggleWildcards => (NID_CHK_WILDCARDS, "Wildcard * ?"),
        Hit::Case(CaseMode::Keep) => (NID_CASE_KEEP, "Case: Keep"),
        Hit::Case(CaseMode::Lower) => (NID_CASE_LOWER, "Case: lower"),
        Hit::Case(CaseMode::Upper) => (NID_CASE_UPPER, "Case: UPPER"),
        Hit::Case(CaseMode::Title) => (NID_CASE_TITLE, "Case: Title"),
        Hit::Case(CaseMode::Snake) => (NID_CASE_SNAKE, "Case: snake"),
        Hit::Case(CaseMode::Kebab) => (NID_CASE_KEBAB, "Case: kebab"),
        Hit::Scope(ApplyScope::NameOnly) => (NID_SCOPE_STEM, "Scope: Stem"),
        Hit::Scope(ApplyScope::NameAndExt) => (NID_SCOPE_FULL, "Scope: Full"),
        Hit::Scope(ApplyScope::ExtOnly) => (NID_SCOPE_EXT, "Scope: Ext"),
        Hit::NumPos(NumberPos::Off) => (NID_NUM_OFF, "Index: Off"),
        Hit::NumPos(NumberPos::Prefix) => (NID_NUM_PREFIX, "Index: Prefix"),
        Hit::NumPos(NumberPos::Suffix) => (NID_NUM_SUFFIX, "Index: Suffix"),
        Hit::NumStartDec => (NID_NUM_START_DEC, "Decrease Start Index"),
        Hit::NumStartInc => (NID_NUM_START_INC, "Increase Start Index"),
        Hit::NumPadDec => (NID_NUM_PAD_DEC, "Decrease Zero Padding"),
        Hit::NumPadInc => (NID_NUM_PAD_INC, "Increase Zero Padding"),
        Hit::ToggleIncludeDirs => (NID_CHK_INCLUDE_DIRS, "Include folders in rename"),
        Hit::ToggleSelectAll => (NID_CHK_SELECT_ALL, "Select all items"),
        Hit::FilterAll => (NID_FILTER_ALL, "Filter: All"),
        Hit::FilterChanged => (NID_FILTER_CHANGED, "Filter: Changed"),
        Hit::ToggleSort => (NID_BTN_SORT, "Sort"),
        Hit::RowCheck(slot) => (NID_ROW_BASE + (slot as u32).min(VISIBLE_ROWS as u32 - 1), "Row Check"),
        Hit::RowBody(slot) => (NID_ROW_BASE + (slot as u32).min(VISIBLE_ROWS as u32 - 1), "Row Body"),
        Hit::BtnUndo => (NID_BTN_UNDO, "Undo"),
        Hit::BtnApply => (NID_BTN_APPLY, "Apply Rename"),
    }
}

/// Builds the complete, deterministic OS-Native Semantic UI v3 tree from the exact painted layout.
pub fn build_semantic_tree(state: &AppState) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let l = &state.layout;

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Role::Command, CAP_COMMAND | CAP_SET_VALUE)
    let ctl_summary = format!(
        "{} | {}/{} ready | undo={} | {}",
        state.dir,
        state.summary.ready,
        state.summary.total,
        state.undo_stack.len(),
        state.rules_summary()
    );
    tree.app_control(
        layout::app_control_rect(),
        "Batch Renamer Control",
        &ctl_summary,
    );

    let in_samples = state.dir.eq_ignore_ascii_case(SAMPLES_DIR);
    let in_home = state.dir.eq_ignore_ascii_case("/home");

    // 1. Navigation & top bar actions (10..14)
    tree.button(NID_NAV_SAMPLES, l.nav_samples, "Samples", true, in_samples);
    tree.button(NID_NAV_HOME, l.nav_home, "/home", true, in_home);
    tree.button(NID_NAV_UP, l.nav_up, "Up Directory", !in_home, false);
    tree.button(NID_BTN_REFRESH, l.btn_refresh, "Refresh", true, false);
    tree.button(NID_BTN_RESET_LAB, l.btn_reset_lab, "Reset Lab", true, false);

    // 2. Presets (20..23)
    let preset_ids = [
        NID_PRESET_PHOTO_WEB,
        NID_PRESET_NUMBERED,
        NID_PRESET_DRAFT_FINAL,
        NID_PRESET_CLEAR,
    ];
    for (i, preset) in PresetKind::ALL.iter().enumerate() {
        let lbl = format!("Preset: {}", preset.label());
        tree.button(
            preset_ids[i],
            l.presets[i],
            &lbl,
            true,
            state.active_preset == Some(*preset),
        );
    }

    // 3. Filter tabs & sort toggle (24..26)
    tree.tab(
        NID_FILTER_ALL,
        l.filter_all,
        "Filter: All",
        !state.filter_changed_only,
        false,
    );
    tree.tab(
        NID_FILTER_CHANGED,
        l.filter_changed,
        "Filter: Changed",
        state.filter_changed_only,
        false,
    );
    tree.button(
        NID_BTN_SORT,
        l.sort_btn,
        if state.sort_asc {
            "Sort A-Z"
        } else {
            "Sort Z-A"
        },
        true,
        false,
    );

    // 4. Checkboxes (30..33)
    tree.checkbox(
        NID_CHK_MATCH_CASE,
        l.toggle_match_case,
        "Match case",
        state.rule.case_sensitive,
        true,
    );
    tree.checkbox(
        NID_CHK_WILDCARDS,
        l.toggle_wildcards,
        "Wildcard * ?",
        state.rule.use_wildcards,
        true,
    );
    tree.checkbox(
        NID_CHK_INCLUDE_DIRS,
        l.toggle_include_dirs,
        "Include folders in rename",
        state.rule.include_dirs,
        true,
    );
    tree.checkbox(
        NID_CHK_SELECT_ALL,
        l.select_all_box,
        "Select all items",
        state.all_selectable_selected(),
        !state.items.is_empty(),
    );

    // 5. Case transform buttons (34..39)
    let case_ids = [
        NID_CASE_KEEP,
        NID_CASE_LOWER,
        NID_CASE_UPPER,
        NID_CASE_TITLE,
        NID_CASE_SNAKE,
        NID_CASE_KEBAB,
    ];
    for (i, mode) in CaseMode::ALL.iter().enumerate() {
        let lbl = format!("Case: {}", mode.label());
        tree.button(
            case_ids[i],
            l.case_btns[i],
            &lbl,
            true,
            state.rule.case_mode == *mode,
        );
    }

    // 6. Scope buttons (40..42)
    let scope_ids = [NID_SCOPE_STEM, NID_SCOPE_FULL, NID_SCOPE_EXT];
    for (i, scope) in ApplyScope::ALL.iter().enumerate() {
        let lbl = format!("Scope: {}", scope.label());
        tree.button(
            scope_ids[i],
            l.scope_btns[i],
            &lbl,
            true,
            state.rule.scope == *scope,
        );
    }

    // 7. Numbering mode, steppers, and adjustable sliders (43..49, 121..122)
    let num_ids = [NID_NUM_OFF, NID_NUM_PREFIX, NID_NUM_SUFFIX];
    for (i, pos) in NumberPos::ALL.iter().enumerate() {
        let lbl = format!("Index: {}", pos.label());
        tree.button(
            num_ids[i],
            l.num_pos_btns[i],
            &lbl,
            true,
            state.rule.num_pos == *pos,
        );
    }
    tree.button(
        NID_NUM_START_DEC,
        l.num_start_dec,
        "Decrease Start Index",
        state.rule.num_start > 0,
        false,
    );
    let start_val = format!("{}", state.rule.num_start);
    tree.slider(
        NID_SLIDER_NUM_START,
        l.num_start_val,
        "Index Start",
        &start_val,
        true,
        false,
    );
    tree.button(
        NID_NUM_START_INC,
        l.num_start_inc,
        "Increase Start Index",
        state.rule.num_start < 9999,
        false,
    );
    tree.button(
        NID_NUM_PAD_DEC,
        l.num_pad_dec,
        "Decrease Zero Padding",
        state.rule.num_pad > 1,
        false,
    );
    let pad_val = format!("{}", state.rule.num_pad);
    tree.slider(
        NID_SLIDER_NUM_PAD,
        l.num_pad_val,
        "Index Pad",
        &pad_val,
        true,
        false,
    );
    tree.button(
        NID_NUM_PAD_INC,
        l.num_pad_inc,
        "Increase Zero Padding",
        state.rule.num_pad < 6,
        false,
    );

    // 8. Bottom primary action buttons (50..51)
    let undo_lbl = state.undo_button_label();
    let apply_lbl = state.apply_button_label();
    tree.button(
        NID_BTN_UNDO,
        l.btn_undo,
        &undo_lbl,
        !state.undo_stack.is_empty(),
        false,
    );
    tree.button(
        NID_BTN_APPLY,
        l.btn_apply,
        &apply_lbl,
        state.summary.can_apply(),
        false,
    );

    // 9. Textboxes (60..64)
    tree.textbox(
        NID_INPUT_PATH,
        l.input_path,
        "Directory Path",
        &state.path_edit,
        state.focused_input == Some(InputField::Path),
    );
    tree.textbox(
        NID_INPUT_FIND,
        l.input_find,
        "Find",
        &state.rule.find,
        state.focused_input == Some(InputField::Find),
    );
    tree.textbox(
        NID_INPUT_REPLACE,
        l.input_replace,
        "Replace With",
        &state.rule.replace,
        state.focused_input == Some(InputField::Replace),
    );
    tree.textbox(
        NID_INPUT_PREFIX,
        l.input_prefix,
        "Prefix",
        &state.rule.prefix,
        state.focused_input == Some(InputField::Prefix),
    );
    tree.textbox(
        NID_INPUT_SUFFIX,
        l.input_suffix,
        "Suffix",
        &state.rule.suffix,
        state.focused_input == Some(InputField::Suffix),
    );

    // 10. Scrollable Live Preview Table container (123) + parented visible rows (80..91)
    let vis = state.visible_indices();
    let list_val = if vis.is_empty() {
        if state.filter_changed_only {
            format!("0 changed items | {}", state.dir)
        } else {
            format!("Empty folder | {}", state.dir)
        }
    } else {
        let first = state.scroll + 1;
        let last = (state.scroll + VISIBLE_ROWS).min(vis.len());
        format!("Showing {first}-{last} of {} | {}", vis.len(), state.dir)
    };
    tree.scrollarea(NID_LIST_PREVIEW, l.table_body, "Live Preview Table", &list_val);

    for slot in 0..VISIBLE_ROWS {
        let abs_pos = state.scroll + slot;
        let Some(&pidx) = vis.get(abs_pos) else {
            break;
        };
        let Some(row) = state.preview.get(pidx) else {
            break;
        };
        let mut st = ST_VISIBLE
            | ST_ENABLED
            | ST_INTERACTIVE
            | CAP_SELECT
            | CAP_INVOKE
            | CAP_TOGGLE;
        if state.focused_row == Some(abs_pos) {
            st |= ST_SELECTED;
        }
        if row.selected {
            st |= ST_CHECKED;
        }
        let raw_lbl = if row.old_name.len() > 56 {
            format!("#{} {}", abs_pos + 1, row.old_name)
        } else {
            row.old_name.clone()
        };
        let lbl = {
            let s = sanitize_utf8(&raw_lbl, 64);
            if s.trim().is_empty() {
                format!("Item {}", abs_pos + 1)
            } else {
                s
            }
        };
        let val = format!(
            "-> {} [{}]{}",
            row.new_name,
            row.status.badge(),
            if row.selected { " (checked)" } else { "" }
        );
        tree.push_child(
            NID_ROW_BASE + slot as u32,
            NID_LIST_PREVIEW,
            Role::ListItem,
            st,
            l.row_rect(slot),
            &lbl,
            &val,
        );
    }

    // 11. Output, summary, inspector, and status readouts (120, 124..126)
    let summary_val = format!(
        "{} items, {} ready, {} conflicts, {} invalid, {} selected",
        state.summary.total,
        state.summary.ready,
        state.summary.collisions,
        state.summary.invalid,
        state.summary.selected
    );
    tree.label_val(
        NID_LBL_SUMMARY,
        l.summary_badge_area,
        "Rename Summary",
        &summary_val,
    );

    let footer = state.footer_text();
    tree.label_val(
        NID_LBL_INSPECTOR,
        l.preview_footer,
        "Selected Item Detail",
        &footer,
    );

    tree.label_val(NID_LBL_STATUS, l.status_area, "Status", &state.status_msg);

    let rules_val = state.rules_summary();
    tree.panel(NID_PANEL_RULES, l.left_panel, "Active Rules", &rules_val);

    tree
}

fn parse_bool_toggle(arg: &str, current: bool) -> Option<bool> {
    let s = arg.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("toggle") {
        Some(!current)
    } else if s.eq_ignore_ascii_case("on")
        || s.eq_ignore_ascii_case("true")
        || s == "1"
    {
        Some(true)
    } else if s.eq_ignore_ascii_case("off")
        || s.eq_ignore_ascii_case("false")
        || s == "0"
    {
        Some(false)
    } else {
        None
    }
}

fn parse_preset(arg: &str) -> Option<PresetKind> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "photo_web" | "photo" | "web" | "0" => Some(PresetKind::PhotoWeb),
        "numbered" | "001" | "1" => Some(PresetKind::Numbered),
        "draft_final" | "draft" | "2" => Some(PresetKind::DraftFinal),
        "clear" | "reset" | "none" | "3" => Some(PresetKind::Clear),
        _ => None,
    }
}

fn parse_case(arg: &str) -> Option<CaseMode> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "keep" => Some(CaseMode::Keep),
        "lower" => Some(CaseMode::Lower),
        "upper" => Some(CaseMode::Upper),
        "title" => Some(CaseMode::Title),
        "snake" => Some(CaseMode::Snake),
        "kebab" => Some(CaseMode::Kebab),
        _ => None,
    }
}

fn parse_scope(arg: &str) -> Option<ApplyScope> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "stem" | "name" | "name_only" => Some(ApplyScope::NameOnly),
        "full" | "name_and_ext" | "both" => Some(ApplyScope::NameAndExt),
        "ext" | "ext_only" => Some(ApplyScope::ExtOnly),
        _ => None,
    }
}

fn parse_index_pos(arg: &str) -> Option<NumberPos> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "off" | "none" => Some(NumberPos::Off),
        "prefix" => Some(NumberPos::Prefix),
        "suffix" => Some(NumberPos::Suffix),
        _ => None,
    }
}

fn unquote_arg(raw: &str) -> &str {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"'))
            || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

/// Execute a structured Semantic Control v3 command on `NID_APP_CTL`.
pub fn execute_command<B: RenamerBackend>(
    state: &mut AppState,
    backend: &mut B,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let ts = now_ms();
    if verb_eq(verb, "cd") {
        let arg = unquote_arg(args);
        if arg.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if arg.eq_ignore_ascii_case("samples") {
            state.handle_click(backend, Hit::NavSamples);
        } else if arg.eq_ignore_ascii_case("home") {
            state.handle_click(backend, Hit::NavHome);
        } else if arg.eq_ignore_ascii_case("up") || arg == ".." {
            state.handle_click(backend, Hit::NavUp);
        } else {
            state.navigate_to(backend, arg);
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "cd", &state.dir, arg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "refresh") {
        state.handle_click(backend, Hit::BtnRefresh);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "refresh", &state.dir, "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "reset_lab") {
        state.handle_click(backend, Hit::BtnResetLab);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "reset_lab", SAMPLES_DIR, "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "preset") {
        let Some(p) = parse_preset(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.apply_preset(p);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "preset", p.label(), "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "find") {
        let val = unquote_arg(args);
        state.set_input_value(backend, InputField::Find, val);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "find", "Find", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "replace") {
        let val = unquote_arg(args);
        state.set_input_value(backend, InputField::Replace, val);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "replace", "Replace With", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "prefix") {
        let val = unquote_arg(args);
        state.set_input_value(backend, InputField::Prefix, val);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "prefix", "Prefix", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "suffix") {
        let val = unquote_arg(args);
        state.set_input_value(backend, InputField::Suffix, val);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "suffix", "Suffix", val);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "match_case") {
        let Some(next) = parse_bool_toggle(args, state.rule.case_sensitive) else {
            return SemanticOutcome::Unsupported;
        };
        state.rule.case_sensitive = next;
        state.active_preset = None;
        state.recompute();
        state.refresh_default_status();
        state.persist_dirty = true;
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "match_case",
            "Match case",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "wildcards") {
        let Some(next) = parse_bool_toggle(args, state.rule.use_wildcards) else {
            return SemanticOutcome::Unsupported;
        };
        state.rule.use_wildcards = next;
        state.active_preset = None;
        state.recompute();
        state.refresh_default_status();
        state.persist_dirty = true;
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "wildcards",
            "Wildcard * ?",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "case") {
        let Some(mode) = parse_case(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.handle_click(backend, Hit::Case(mode));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "case", "Case", mode.code());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "scope") {
        let Some(scope) = parse_scope(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.handle_click(backend, Hit::Scope(scope));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "scope", "Scope", scope.code());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "index") {
        let Some(pos) = parse_index_pos(args) else {
            return SemanticOutcome::Unsupported;
        };
        state.handle_click(backend, Hit::NumPos(pos));
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "index", "Index", pos.code());
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "index.start") {
        let Some(v) = parse_adjust_delta(args, state.rule.num_start as i32, 1, 0, 9999) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_num_start(v as u32);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "index.start",
            "Index Start",
            &format!("{}", state.rule.num_start),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "index.pad") {
        let Some(v) = parse_adjust_delta(args, state.rule.num_pad as i32, 1, 1, 6) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_num_pad(v as u8);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "index.pad",
            "Index Pad",
            &format!("{}", state.rule.num_pad),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "index.step") {
        let Some(v) = parse_adjust_delta(args, state.rule.num_step as i32, 1, 1, 1000) else {
            return SemanticOutcome::Unsupported;
        };
        state.set_num_step(v as u32);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "index.step",
            "Index Step",
            &format!("{}", state.rule.num_step),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "index.sep") {
        let sep = unquote_arg(args);
        state.set_num_sep(sep);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "index.sep", "Index Sep", sep);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "include_dirs") {
        let Some(next) = parse_bool_toggle(args, state.rule.include_dirs) else {
            return SemanticOutcome::Unsupported;
        };
        if next != state.rule.include_dirs {
            state.handle_click(backend, Hit::ToggleIncludeDirs);
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "include_dirs",
            "Include folders",
            if next { "on" } else { "off" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "filter") {
        let arg = args.trim().to_ascii_lowercase();
        match arg.as_str() {
            "all" => state.handle_click(backend, Hit::FilterAll),
            "changed" => state.handle_click(backend, Hit::FilterChanged),
            _ => return SemanticOutcome::Unsupported,
        }
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "filter", "Preview Filter", &arg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "sort") {
        let arg = args.trim().to_ascii_lowercase();
        match arg.as_str() {
            "" | "toggle" => state.handle_click(backend, Hit::ToggleSort),
            "asc" | "az" | "a-z" => {
                if !state.sort_asc {
                    state.handle_click(backend, Hit::ToggleSort);
                }
            }
            "desc" | "za" | "z-a" => {
                if state.sort_asc {
                    state.handle_click(backend, Hit::ToggleSort);
                }
            }
            _ => return SemanticOutcome::Unsupported,
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "sort",
            "Sort",
            if state.sort_asc { "asc" } else { "desc" },
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "select_all") {
        let arg = args.trim();
        if arg.is_empty() || arg.eq_ignore_ascii_case("toggle") {
            state.toggle_select_all();
        } else if let Some(b) = parse_bool_toggle(arg, state.all_selectable_selected()) {
            state.set_all_selected(b);
        } else {
            return SemanticOutcome::Unsupported;
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "select_all",
            "Select all",
            &format!("{} selected", state.summary.selected),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "row.select") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let vis = state.visible_indices();
        if idx >= vis.len() {
            return SemanticOutcome::Unsupported;
        }
        state.focused_input = None;
        state.focused_row = Some(idx);
        if idx < state.scroll {
            state.scroll = idx;
        } else if idx >= state.scroll + VISIBLE_ROWS {
            state.scroll = idx + 1 - VISIBLE_ROWS;
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "row.select",
            "Live Preview Table",
            &format!("row={idx}"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "row.toggle") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let vis = state.visible_indices();
        if idx >= vis.len() {
            return SemanticOutcome::Unsupported;
        }
        state.focused_input = None;
        let _ = state.toggle_row_at_visible_pos(idx);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "row.toggle",
            "Live Preview Table",
            &format!("row={idx}"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "row.activate") {
        let Ok(idx) = args.trim().parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        let vis = state.visible_indices();
        if idx >= vis.len() {
            return SemanticOutcome::Unsupported;
        }
        let _ = state.activate_row_at_visible_pos(backend, idx);
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "row.activate",
            "Live Preview Table",
            &format!("row={idx}"),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "scroll") {
        if !state.scroll_preview(args) {
            return SemanticOutcome::Unsupported;
        }
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "scroll",
            "Live Preview Table",
            &format!("offset={}", state.scroll),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "apply") {
        state.apply_rename(backend);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "apply", &state.dir, &state.status_msg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        state.undo_last(backend);
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "undo", &state.dir, &state.status_msg);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "help") {
        state.set_status(
            StatusTone::Info,
            format!(
                "Commands ({}): cd, preset, find, replace, prefix, suffix, case, scope, index, apply, undo, schema, status",
                COMMANDS.len()
            ),
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "help", "renamer", "ok");
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let json = schema_json(state);
        let tree = build_semantic_tree(state);
        state.set_status(
            StatusTone::Info,
            format!(
                "Schema v3: {} cmds, {} nodes, {} bytes",
                COMMANDS.len(),
                tree.len(),
                json.len()
            ),
        );
        state.sem_log.log_cmd(
            ts,
            LogActor::Agent,
            0,
            "schema",
            "renamer",
            &format!("{}B", json.len()),
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        state.set_status(
            StatusTone::Info,
            format!(
                "{} | {}/{} ready (conf={}, inv={}) | undo={} | {}",
                state.dir,
                state.summary.ready,
                state.summary.total,
                state.summary.collisions,
                state.summary.invalid,
                state.undo_stack.len(),
                state.rules_summary()
            ),
        );
        state.sem_log.log_cmd(ts, LogActor::Agent, 0, "status", &state.dir, "ok");
        return SemanticOutcome::Ok;
    }

    SemanticOutcome::Unsupported
}

/// Direct zero-coordinate `OP_SEMANTIC_ACT` handler covering ALL 8 `SemanticAction` variants.
pub fn handle_semantic_act<B: RenamerBackend>(
    state: &mut AppState,
    backend: &mut B,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    match node_id {
        // Root Command/Action Controller (`NID_APP_CTL = 1`): Command + SetValue fallback
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(state, backend, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Navigation buttons
        NID_NAV_SAMPLES => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.handle_click(backend, Hit::NavSamples);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_NAV_HOME => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                state.handle_click(backend, Hit::NavHome);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_NAV_UP => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::NavUp);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BTN_REFRESH => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::BtnRefresh);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BTN_RESET_LAB => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::BtnResetLab);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Presets
        NID_PRESET_PHOTO_WEB
        | NID_PRESET_NUMBERED
        | NID_PRESET_DRAFT_FINAL
        | NID_PRESET_CLEAR => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let preset = match node_id {
                    NID_PRESET_PHOTO_WEB => PresetKind::PhotoWeb,
                    NID_PRESET_NUMBERED => PresetKind::Numbered,
                    NID_PRESET_DRAFT_FINAL => PresetKind::DraftFinal,
                    _ => PresetKind::Clear,
                };
                state.handle_click(backend, Hit::Preset(preset));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Filter tabs
        NID_FILTER_ALL => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.handle_click(backend, Hit::FilterAll);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_FILTER_CHANGED => match action {
            SemanticAction::Select | SemanticAction::Invoke => {
                state.handle_click(backend, Hit::FilterChanged);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Sort toggle button
        NID_BTN_SORT => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                state.handle_click(backend, Hit::ToggleSort);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Checkboxes
        NID_CHK_MATCH_CASE => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.handle_click(backend, Hit::ToggleMatchCase);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHK_WILDCARDS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.handle_click(backend, Hit::ToggleWildcards);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHK_INCLUDE_DIRS => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.handle_click(backend, Hit::ToggleIncludeDirs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHK_SELECT_ALL => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                state.handle_click(backend, Hit::ToggleSelectAll);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Case transform buttons
        NID_CASE_KEEP..=NID_CASE_KEBAB => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_CASE_KEEP) as usize;
                if let Some(&mode) = CaseMode::ALL.get(idx) {
                    state.handle_click(backend, Hit::Case(mode));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Scope buttons
        NID_SCOPE_STEM..=NID_SCOPE_EXT => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_SCOPE_STEM) as usize;
                if let Some(&scope) = ApplyScope::ALL.get(idx) {
                    state.handle_click(backend, Hit::Scope(scope));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Index / numbering buttons
        NID_NUM_OFF..=NID_NUM_SUFFIX => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (node_id - NID_NUM_OFF) as usize;
                if let Some(&pos) = NumberPos::ALL.get(idx) {
                    state.handle_click(backend, Hit::NumPos(pos));
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::NotFound
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Start & Pad steppers + adjustable sliders
        NID_NUM_START_DEC => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::NumStartDec);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUM_START_INC => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::NumStartInc);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SLIDER_NUM_START => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(v) = parse_adjust_delta(arg, state.rule.num_start as i32, 1, 0, 9999)
                else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_num_start(v as u32);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUM_PAD_DEC => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::NumPadDec);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_NUM_PAD_INC => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::NumPadInc);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SLIDER_NUM_PAD => match action {
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                let Some(v) = parse_adjust_delta(arg, state.rule.num_pad as i32, 1, 1, 6) else {
                    return SemanticOutcome::Unsupported;
                };
                state.set_num_pad(v as u8);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Bottom primary actions
        NID_BTN_UNDO => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::BtnUndo);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BTN_APPLY => match action {
            SemanticAction::Invoke => {
                state.handle_click(backend, Hit::BtnApply);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        // Textboxes
        NID_INPUT_PATH | NID_INPUT_FIND | NID_INPUT_REPLACE | NID_INPUT_PREFIX
        | NID_INPUT_SUFFIX => {
            let field = match node_id {
                NID_INPUT_PATH => InputField::Path,
                NID_INPUT_FIND => InputField::Find,
                NID_INPUT_REPLACE => InputField::Replace,
                NID_INPUT_PREFIX => InputField::Prefix,
                _ => InputField::Suffix,
            };
            match action {
                SemanticAction::SetValue(text) => {
                    state.set_input_value(backend, field, text);
                    SemanticOutcome::Ok
                }
                SemanticAction::Focus | SemanticAction::Invoke => {
                    state.focus_input(field);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Scrollable Live Preview Table
        NID_LIST_PREVIEW => match action {
            SemanticAction::Scroll(arg) => {
                if state.scroll_preview(arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                state.focused_input = None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },

        // Visible preview table rows
        NID_ROW_BASE..=NID_ROW_END => {
            let slot = (node_id - NID_ROW_BASE) as usize;
            let vis = state.visible_indices();
            let abs_pos = state.scroll + slot;
            if abs_pos >= vis.len() {
                return SemanticOutcome::NotFound;
            }
            match action {
                SemanticAction::Select | SemanticAction::Focus => {
                    state.focused_input = None;
                    state.focused_row = Some(abs_pos);
                    SemanticOutcome::Ok
                }
                SemanticAction::Toggle => {
                    state.focused_input = None;
                    let _ = state.toggle_row_at_visible_pos(abs_pos);
                    SemanticOutcome::Ok
                }
                SemanticAction::Invoke => {
                    let _ = state.activate_row_at_visible_pos(backend, abs_pos);
                    SemanticOutcome::Ok
                }
                SemanticAction::Scroll(arg) => {
                    if state.scroll_preview(arg) {
                        SemanticOutcome::Ok
                    } else {
                        SemanticOutcome::Unsupported
                    }
                }
                _ => SemanticOutcome::Unsupported,
            }
        }

        // Read-only labels/panels
        NID_LBL_SUMMARY | NID_LBL_INSPECTOR | NID_LBL_STATUS | NID_PANEL_RULES => {
            SemanticOutcome::Unsupported
        }

        _ => SemanticOutcome::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        engine::{default_sample_items, execute_two_phase_rename, sort_items, FileItem, FileSystemOps},
        layout::{WIN_H, WIN_W},
    };
    use alloc::{
        collections::{BTreeMap, BTreeSet},
        vec,
        vec::Vec,
    };
    use app_semantic::{
        assert_logger_bounded_and_redacted, dispatch_action_logged, LogKind, SCHEMA_JSON_MAX,
        ST_FOCUSED, ST_SECRET,
    };

    struct MockFs<'a> {
        items: &'a mut Vec<FileItem>,
    }

    impl<'a> FileSystemOps for MockFs<'a> {
        fn rename(&mut self, old_path: &str, new_path: &str) -> Result<(), String> {
            let old_name = old_path.rsplit('/').next().unwrap_or(old_path);
            let new_name = new_path.rsplit('/').next().unwrap_or(new_path);
            let new_low = new_name.to_ascii_lowercase();
            if self
                .items
                .iter()
                .any(|it| it.name.to_ascii_lowercase() == new_low)
            {
                return Err(String::from("EEXIST"));
            }
            if let Some(it) = self
                .items
                .iter_mut()
                .find(|it| it.name.eq_ignore_ascii_case(old_name))
            {
                it.name = String::from(new_name);
                Ok(())
            } else {
                Err(String::from("ENOENT"))
            }
        }
    }

    struct MockBackend {
        dirs: BTreeMap<String, Vec<FileItem>>,
    }

    impl MockBackend {
        fn new() -> Self {
            let mut dirs = BTreeMap::new();
            dirs.insert(
                String::from("/home"),
                vec![
                    FileItem::dir("apps", true),
                    FileItem::dir("photos", false),
                    FileItem::file("notes.txt", 42),
                ],
            );
            dirs.insert(
                String::from("/home/photos"),
                vec![
                    FileItem::file("A.JPG", 100),
                    FileItem::file("B.JPG", 200),
                ],
            );
            let mut many = Vec::new();
            for i in 1..=20 {
                many.push(FileItem::file(format!("Frame_{i:02}.png"), 1024));
            }
            dirs.insert(String::from("/home/many"), many);
            Self { dirs }
        }
    }

    impl RenamerBackend for MockBackend {
        fn list_dir(&mut self, dir: &str, ascending: bool) -> Result<Vec<FileItem>, String> {
            let mut items = self
                .dirs
                .get(dir)
                .cloned()
                .ok_or_else(|| format!("Cannot open {dir} (ENOENT)"))?;
            sort_items(&mut items, ascending);
            Ok(items)
        }

        fn seed_samples(&mut self, reset: bool) -> bool {
            if reset || !self.dirs.contains_key(SAMPLES_DIR) {
                self.dirs
                    .insert(String::from(SAMPLES_DIR), default_sample_items());
            }
            true
        }

        fn rename_batch(
            &mut self,
            dir: &str,
            ops: &[(String, String)],
            nonce: u64,
        ) -> Result<usize, String> {
            let Some(items) = self.dirs.get_mut(dir) else {
                return Err(String::from("ENOENT"));
            };
            let mut vfs = MockFs { items };
            execute_two_phase_rename(&mut vfs, dir, ops, nonce)
        }
    }

    #[test]
    fn semantic_tree_valid_v3_in_default_and_alternate_states() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 1);

        // Default state (Photo & Web preset on 10 sample items)
        let t0 = build_semantic_tree(&state);
        t0.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t0.len() <= app_semantic::MAX_NODES);
        assert_eq!(t0.find(NID_APP_CTL).unwrap().role, Role::Command);
        assert_eq!(t0.find(NID_LIST_PREVIEW).unwrap().role, Role::ScrollArea);
        assert_eq!(t0.find(NID_ROW_BASE).unwrap().parent_id, NID_LIST_PREVIEW);
        assert_eq!(t0.find(NID_SLIDER_NUM_START).unwrap().role, Role::Slider);
        assert_eq!(t0.find(NID_SLIDER_NUM_PAD).unwrap().role, Role::Slider);
        assert!(t0.find(NID_LBL_SUMMARY).unwrap().value.contains("8 ready"));
        assert!(t0.find(NID_LBL_STATUS).unwrap().value.contains("8 of 10"));
        assert_eq!(t0.find(NID_INPUT_FIND).unwrap().value, "IMG_2026_");
        assert_eq!(t0.find(NID_INPUT_REPLACE).unwrap().value, "trip_");
        assert!(t0
            .find(NID_ROW_BASE)
            .unwrap()
            .value
            .contains("capture_raw_01.png"));
        for n in t0.nodes() {
            assert_eq!(n.states & ST_SECRET, 0);
        }

        // Alternate state 1: Numbered 001 preset
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_PRESET_NUMBERED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let t1 = build_semantic_tree(&state);
        t1.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_ne!(t0.fingerprint(), t1.fingerprint());
        assert!(t1.find(NID_LBL_SUMMARY).unwrap().value.contains("10 ready"));
        assert!(t1
            .find(NID_ROW_BASE)
            .unwrap()
            .value
            .contains("001_Capture_Raw_01.PNG"));

        // Alternate state 2: Clear rules + Changed filter (empty visible list!)
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_PRESET_CLEAR, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_FILTER_CHANGED, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        let t2 = build_semantic_tree(&state);
        t2.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert!(t2.find(NID_ROW_BASE).is_none());
        assert!(t2
            .find(NID_LIST_PREVIEW)
            .unwrap()
            .value
            .contains("0 changed items"));

        // Alternate state 3: Navigate to /home
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_FILTER_ALL, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_NAV_HOME, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let t3 = build_semantic_tree(&state);
        t3.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(t3.find(NID_INPUT_PATH).unwrap().value, "/home");
    }

    #[test]
    fn semantic_actions_cover_all_8_variants_and_errors() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 10);

        // Unknown ID -> NotFound
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, 999999, SemanticAction::Invoke),
            SemanticOutcome::NotFound
        );
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_ROW_BASE + 11, SemanticAction::Select),
            SemanticOutcome::NotFound
        );
        // Unsupported action on read-only status label and button
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_LBL_STATUS, SemanticAction::Invoke),
            SemanticOutcome::Unsupported
        );
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_BTN_APPLY,
                SemanticAction::SetValue("nope")
            ),
            SemanticOutcome::Unsupported
        );

        // 1. Focus
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_INPUT_FIND, SemanticAction::Focus),
            SemanticOutcome::Ok
        );
        assert_ne!(
            build_semantic_tree(&state).find(NID_INPUT_FIND).unwrap().states & ST_FOCUSED,
            0
        );

        // 2. SetValue on inputs
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_INPUT_FIND,
                SemanticAction::SetValue("Draft")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_INPUT_REPLACE,
                SemanticAction::SetValue("Final")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_INPUT_PREFIX,
                SemanticAction::SetValue("2026_")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.find, "Draft");
        assert_eq!(state.rule.replace, "Final");
        assert_eq!(state.rule.prefix, "2026_");

        // 3. Toggle checkboxes & row
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_CHK_MATCH_CASE, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(state.rule.case_sensitive);
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_CHK_WILDCARDS, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert!(state.rule.use_wildcards);

        // 4. Select case, scope, row
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_CASE_KEBAB, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.case_mode, CaseMode::Kebab);
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_SCOPE_STEM, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.scope, ApplyScope::NameOnly);
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_ROW_BASE + 2, SemanticAction::Select),
            SemanticOutcome::Ok
        );
        assert_eq!(state.focused_row, Some(2));
        let was_checked = state.preview[2].selected;
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_ROW_BASE + 2, SemanticAction::Toggle),
            SemanticOutcome::Ok
        );
        assert_ne!(state.preview[2].selected, was_checked);

        // 5. Adjust on sliders (Start Index & Zero Pad)
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_SLIDER_NUM_START,
                SemanticAction::Adjust("+9")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.num_start, 10);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_SLIDER_NUM_PAD,
                SemanticAction::Adjust("=5")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.num_pad, 5);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_SLIDER_NUM_PAD,
                SemanticAction::Adjust("dec")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.num_pad, 4);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_SLIDER_NUM_PAD,
                SemanticAction::Adjust("bogus")
            ),
            SemanticOutcome::Unsupported
        );

        // 6. Scroll on ScrollArea (navigate to /home/many with 20 files first)
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_INPUT_PATH,
                SemanticAction::SetValue("/home/many")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.items.len(), 20);
        assert_eq!(state.scroll, 0);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_LIST_PREVIEW,
                SemanticAction::Scroll("down")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.scroll, 1);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_LIST_PREVIEW,
                SemanticAction::Scroll("bottom")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.scroll, 8);
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_LIST_PREVIEW,
                SemanticAction::Scroll("top")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.scroll, 0);

        // 7 & 8. Command + SetValue fallback on NID_APP_CTL
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_APP_CTL,
                SemanticAction::SetValue("cd /home/photos")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.dir, "/home/photos");
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_APP_CTL,
                SemanticAction::Command("cd /etc/passwd")
            ),
            SemanticOutcome::Ok
        );
        assert_eq!(state.dir, "/home/photos");
        assert_eq!(state.status_tone, StatusTone::Warn);
    }

    #[test]
    fn app_ctl_commands_cover_full_feature_surface() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 100);

        for cmd in [
            "preset numbered",
            "index.start =5",
            "index.pad =4",
            "index.step =2",
            "index.sep -",
            "prefix trip_",
            "suffix _v2",
            "find IMG_2026_",
            "replace cam_",
            "match_case on",
            "wildcards on",
            "case lower",
            "scope stem",
            "include_dirs on",
            "filter changed",
            "filter all",
            "sort desc",
            "sort asc",
            "select_all off",
            "select_all on",
            "row.select 2",
            "row.toggle 2",
            "row.toggle 2",
            "apply",
            "undo",
            "cd /home/many",
            "scroll down",
            "scroll top",
            "cd /home",
            "row.activate 1",
            "cd up",
            "cd samples",
            "refresh",
            "reset_lab",
            "help",
            "schema",
            "status",
        ] {
            assert_eq!(
                handle_semantic_act(
                    &mut state,
                    &mut backend,
                    NID_APP_CTL,
                    SemanticAction::Command(cmd)
                ),
                SemanticOutcome::Ok,
                "command {:?} should succeed",
                cmd
            );
        }

        // Verify bad commands return Unsupported cleanly
        for bad in [
            "",
            "unknown_verb",
            "preset bogus",
            "case rainbow",
            "scope galaxy",
            "index middle",
            "index.start nope",
            "index.pad nope",
            "index.step nope",
            "filter invalid",
            "sort random",
            "row.select 999",
            "scroll sideways",
        ] {
            assert_eq!(
                handle_semantic_act(
                    &mut state,
                    &mut backend,
                    NID_APP_CTL,
                    SemanticAction::Command(bad)
                ),
                SemanticOutcome::Unsupported,
                "expected Unsupported for {:?}",
                bad
            );
        }

        build_semantic_tree(&state).assert_valid_v3(WIN_W as i32, WIN_H as i32);
    }

    #[test]
    fn full_llm_semantic_rename_and_undo_workflow() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 100);

        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_PRESET_NUMBERED, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_NUM_START_INC, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        assert_eq!(state.rule.num_start, 2);

        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_BTN_APPLY, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let after_apply = build_semantic_tree(&state);
        after_apply.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(after_apply.find(NID_BTN_UNDO).unwrap().label, "Undo (1)");
        assert!(after_apply
            .find(NID_LBL_STATUS)
            .unwrap()
            .value
            .contains("Renamed 10 item(s)"));
        assert!(state.items.iter().any(|it| it.name == "002_Capture_Raw_01.PNG"));

        assert_eq!(
            handle_semantic_act(&mut state, &mut backend, NID_BTN_UNDO, SemanticAction::Invoke),
            SemanticOutcome::Ok
        );
        let after_undo = build_semantic_tree(&state);
        after_undo.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        assert_eq!(after_undo.find(NID_BTN_UNDO).unwrap().label, "Undo");
        assert!(state.items.iter().any(|it| it.name == "Capture_Raw_01.PNG"));
    }

    #[test]
    fn interactive_labels_are_unique_and_conflict_invalid_states_report_cleanly() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 200);

        let t = build_semantic_tree(&state);
        t.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let mut labels = BTreeSet::new();
        for n in t.nodes() {
            if (n.states & ST_INTERACTIVE) != 0 {
                assert!(n.label.len() <= app_semantic::LABEL_MAX);
                assert!(
                    labels.insert(n.label.clone()),
                    "duplicate interactive label '{}' (id={})",
                    n.label,
                    n.id
                );
            }
        }
        assert_eq!(t.len(), 57); // NID_APP_CTL + 46 static/readout + 10 sample rows

        // Invalid filename disables Apply
        assert_eq!(
            handle_semantic_act(
                &mut state,
                &mut backend,
                NID_INPUT_PREFIX,
                SemanticAction::SetValue("bad:prefix/")
            ),
            SemanticOutcome::Ok
        );
        let t_inv = build_semantic_tree(&state);
        t_inv.assert_valid_v3(WIN_W as i32, WIN_H as i32);
        let apply_node = t_inv.find(NID_BTN_APPLY).unwrap();
        assert_eq!(apply_node.label, "Fix Invalid Names");
        assert_eq!(apply_node.states & ST_ENABLED, 0);
        assert!(t_inv.find(NID_LBL_SUMMARY).unwrap().value.contains("10 invalid"));
    }

    #[test]
    fn semantic_logger_dispatch_bounded_and_redacted() {
        let mut backend = MockBackend::new();
        let mut state = AppState::new(&mut backend, None, 1);
        assert!(
            state.sem_log.entries().iter().any(|e| e.verb == "app.start"),
            "AppState::new must log app.start"
        );

        let pre_tree = build_semantic_tree(&state);
        let mut log_for_dispatch =
            core::mem::replace(&mut state.sem_log, SemanticLogger::new("renamer"));
        let out = dispatch_action_logged(
            NID_APP_CTL,
            7,
            Some(SemanticAction::SetValue("preset numbered")),
            &mut log_for_dispatch,
            1000,
            Some(&pre_tree),
            |nid, act| handle_semantic_act(&mut state, &mut backend, nid, act),
        );
        let inner = core::mem::replace(&mut state.sem_log, log_for_dispatch);
        merge_semantic_log(&mut state.sem_log, &inner);
        assert_eq!(out, SemanticOutcome::Ok);
        assert_eq!(state.active_preset, Some(PresetKind::Numbered));
        assert!(state
            .sem_log
            .entries()
            .iter()
            .any(|e| e.kind == LogKind::Cmd && e.verb == "command"));

        assert_logger_bounded_and_redacted(&mut state.sem_log);
    }

    #[test]
    fn schema_json_valid_bounded_and_matches_checked_in_artifact() {
        let mut backend = MockBackend::new();
        let state = AppState::new(&mut backend, None, 1);
        let json = schema_json(&state);
        assert!(
            json.len() <= SCHEMA_JSON_MAX,
            "schema_json exceeded 8 KiB: {} bytes",
            json.len()
        );
        assert!(json.contains("\"app_id\":\"renamer\""));
        for cmd in COMMANDS {
            let needle = format!("\"verb\":\"{}\"", cmd.verb);
            assert!(
                json.contains(&needle),
                "schema_json missing command verb {}",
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
}
