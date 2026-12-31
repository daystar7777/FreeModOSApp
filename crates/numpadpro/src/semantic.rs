//! NumPad Pro — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router (all 8 `SemanticAction` variants + `NID_APP_CTL`).
//! Publishes bounded (`<= 120` nodes), deterministic, pairwise non-overlapping nodes
//! with `CAP_*` bits, `Role::Slider` CSS base control, and `Role::ScrollArea` sheet parent.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq,
    CommandSpec, LogActor, Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree,
    CAP_ADJUST, CAP_INVOKE, CAP_SCROLL, CAP_SELECT, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED,
    ST_INTERACTIVE, ST_SELECTED, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::doc::{
    now_ms, FocusField, NumPadDoc, PRESETS, PRESET_COUNT, SNIPPETS, SNIPPET_COUNT,
};
use crate::eval::AnswerKind;
use crate::layout::{self, STATUS_RECT, VISIBLE_ROWS};

// Unique stable non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_PRESET_BASE: u32 = 10; // 10..=13 (4 sheet preset tabs)
pub const NID_UNDO: u32 = 14;
pub const NID_REDO: u32 = 15;
pub const NID_ADD_LINE: u32 = 16;
pub const NID_CLEAR: u32 = 17;
pub const NID_COPY_SEL: u32 = 18;
pub const NID_SAVE_JSON: u32 = 19;
pub const NID_LOAD_JSON: u32 = 20;
pub const NID_EXPORT_MD: u32 = 21;
pub const NID_EXPORT_TXT: u32 = 22;
pub const NID_CSS_BASE: u32 = 23;

pub const NID_DUP_LINE: u32 = 24;
pub const NID_DEL_LINE: u32 = 25;
pub const NID_MOVE_UP: u32 = 26;
pub const NID_MOVE_DOWN: u32 = 27;
pub const NID_SNIPPET_BASE: u32 = 30; // 30..=39 (10 quick insert snippets)
pub const NID_SCROLL_UP: u32 = 40;
pub const NID_SCROLL_DOWN: u32 = 41;
pub const NID_SHEET_SCROLL: u32 = 45; // ScrollArea parent for visible sheet line expressions/answers

pub const NID_LINE_EXPR_BASE: u32 = 50; // 50..=63 (14 visible expression textboxes)
pub const NID_LINE_ANS_BASE: u32 = 70; // 70..=83 (14 visible live answer copy buttons)

pub const NID_PATH_INPUT: u32 = 90;
pub const NID_COPY_ALL: u32 = 91;
pub const NID_INSERT_SUM: u32 = 92;
pub const NID_SUMMARY: u32 = 93;
pub const NID_STATUS: u32 = 94;

/// Complete declarative Semantic Control v3 command surface for NumPad Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "preset",
        args: "<0..3|mix|budget|dev|units>",
        summary: "Load preset calculation sheet",
    },
    CommandSpec {
        verb: "eval",
        args: "<EXPR>",
        summary: "Evaluate expression with sheet vars",
    },
    CommandSpec {
        verb: "line.set",
        args: "idx=<1..N> expr=<TEXT>",
        summary: "Edit line expression by 1-based index",
    },
    CommandSpec {
        verb: "line.add",
        args: "[EXPR]",
        summary: "Insert calculation line after selection",
    },
    CommandSpec {
        verb: "line.select",
        args: "<1..N|up|down>",
        summary: "Select calculation line",
    },
    CommandSpec {
        verb: "line.dup",
        args: "",
        summary: "Duplicate selected line",
    },
    CommandSpec {
        verb: "line.delete",
        args: "",
        summary: "Delete selected line",
    },
    CommandSpec {
        verb: "line.move",
        args: "<up|down>",
        summary: "Move selected line up or down",
    },
    CommandSpec {
        verb: "var.set",
        args: "<NAME>=<EXPR>",
        summary: "Define or update sheet variable",
    },
    CommandSpec {
        verb: "vars",
        args: "",
        summary: "Show active variables in status",
    },
    CommandSpec {
        verb: "convert",
        args: "<EXPR>",
        summary: "Append unit, FX, TZ or dev conversion",
    },
    CommandSpec {
        verb: "snippet",
        args: "<0..9>",
        summary: "Insert quick conversion snippet",
    },
    CommandSpec {
        verb: "sum",
        args: "",
        summary: "Insert running sum line",
    },
    CommandSpec {
        verb: "css_base",
        args: "<+N|-N|=N|cycle|min|max>",
        summary: "Adjust CSS root font px (8..32)",
    },
    CommandSpec {
        verb: "scroll",
        args: "<up|down|page_up|page_down|top|bottom|+N|-N>",
        summary: "Scroll calculation notebook",
    },
    CommandSpec {
        verb: "clear",
        args: "",
        summary: "Clear calculation sheet",
    },
    CommandSpec {
        verb: "copy",
        args: "<selected|all|idx=<1..N>>",
        summary: "Copy answer(s) to clipboard",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last edit",
    },
    CommandSpec {
        verb: "redo",
        args: "",
        summary: "Redo undone edit",
    },
    CommandSpec {
        verb: "path",
        args: "<FILE_PATH>",
        summary: "Set .numpad.json sheet path",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save sheet to .numpad.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load sheet from .numpad.json",
    },
    CommandSpec {
        verb: "export",
        args: "<md|txt>",
        summary: "Export Markdown or Plain Text",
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
        summary: "Refresh sheet summary status",
    },
];

pub fn visible_line_count(doc: &NumPadDoc) -> usize {
    doc.lines
        .len()
        .saturating_sub(doc.scroll_top)
        .min(VISIBLE_ROWS)
}

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for NumPad Pro.
pub fn schema_json(doc: &NumPadDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("numpadpro", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

/// Build the bounded (`<= 120` nodes, pairwise non-overlapping) OS-Native Semantic Tree v3.
pub fn build_semantic_tree(doc: &NumPadDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Reserved Root Command/Action Controller (`NID_APP_CTL = 1`)
    let ctl_summary = format!(
        "{} | {} lines | {} vars | {}px | {}",
        doc.title,
        doc.lines.len(),
        doc.vars.len(),
        doc.css_base_px,
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "NumPad Pro Control", &ctl_summary);

    // 1. Row 1 Toolbar (14 interactive controls)
    for (i, preset) in PRESETS.iter().enumerate() {
        tree.tab(
            NID_PRESET_BASE + i as u32,
            layout::preset_rect(i),
            preset.full_name,
            doc.preset_idx == i,
            false,
        );
    }
    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);
    tree.button(NID_ADD_LINE, layout::add_line_rect(), "Add Calculation Line", true, false);
    tree.button(NID_CLEAR, layout::clear_rect(), "Clear Sheet", true, false);
    tree.button(NID_COPY_SEL, layout::copy_rect(), "Copy Selected Answer", true, false);
    tree.button(NID_SAVE_JSON, layout::save_rect(), "Save Sheet (.numpad.json)", true, false);
    tree.button(NID_LOAD_JSON, layout::load_rect(), "Load Sheet (.numpad.json)", true, false);
    tree.button(NID_EXPORT_MD, layout::export_md_rect(), "Export Markdown Report (.md)", true, false);
    tree.button(NID_EXPORT_TXT, layout::export_txt_rect(), "Export Plain Text Sheet (.txt)", true, false);
    let base_val = format!("{}px", doc.css_base_px);
    tree.push(
        NID_CSS_BASE,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_ADJUST | CAP_SET_VALUE,
        layout::css_base_rect(),
        "CSS Root Base",
        &base_val,
    );

    // 2. Row 2 Line Tools & Quick Snippets (16 interactive controls)
    tree.button(NID_DUP_LINE, layout::dup_line_rect(), "Duplicate Selected Line", true, false);
    tree.button(NID_DEL_LINE, layout::del_line_rect(), "Delete Selected Line", true, false);
    tree.button(NID_MOVE_UP, layout::move_up_rect(), "Move Line Up", doc.selected_line > 0, false);
    tree.button(
        NID_MOVE_DOWN,
        layout::move_down_rect(),
        "Move Line Down",
        doc.selected_line + 1 < doc.lines.len(),
        false,
    );
    for (i, sn) in SNIPPETS.iter().enumerate() {
        tree.button(NID_SNIPPET_BASE + i as u32, layout::snippet_rect(i), sn.desc, true, false);
    }
    tree.button(NID_SCROLL_UP, layout::scroll_up_rect(), "Scroll Sheet Up", doc.scroll_top > 0, false);
    tree.button(
        NID_SCROLL_DOWN,
        layout::scroll_down_rect(),
        "Scroll Sheet Down",
        doc.scroll_top + VISIBLE_ROWS < doc.lines.len(),
        false,
    );

    // 3. Sheet ScrollArea parent + Main Split-Column Calculation Sheet (up to 14 x 2 = 28 children)
    let vis = visible_line_count(doc);
    let sheet_val = format!(
        "Lines {}-{}/{} | Selected #{}",
        if doc.lines.is_empty() { 0 } else { doc.scroll_top + 1 },
        doc.scroll_top + vis,
        doc.lines.len(),
        doc.selected_line + 1
    );
    tree.scrollarea(
        NID_SHEET_SCROLL,
        layout::sheet_scroll_rect(),
        "Calculation Sheet",
        &sheet_val,
    );
    for row in 0..vis {
        let line_idx = doc.scroll_top + row;
        let line_txt = &doc.lines[line_idx];
        let is_sel = doc.selected_line == line_idx;
        let expr_lbl = format!("Line {} Expression", line_idx + 1);
        let mut expr_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SET_VALUE | CAP_SCROLL;
        if is_sel && doc.focus == FocusField::Sheet {
            expr_st |= ST_FOCUSED;
        }
        if is_sel {
            expr_st |= ST_SELECTED;
        }
        tree.push_child(
            NID_LINE_EXPR_BASE + row as u32,
            NID_SHEET_SCROLL,
            Role::Textbox,
            expr_st,
            layout::line_expr_rect(row),
            &expr_lbl,
            line_txt,
        );

        let ev = &doc.evals[line_idx];
        let copyable = !ev.display.is_empty() && ev.kind != AnswerKind::Error;
        let ans_lbl = if ev.display.is_empty() {
            format!("Line {} Answer (empty)", line_idx + 1)
        } else {
            format!("Line {} Answer: {}", line_idx + 1, ev.display)
        };
        let mut ans_st = ST_VISIBLE | ST_INTERACTIVE | CAP_INVOKE | CAP_SELECT;
        if copyable {
            ans_st |= ST_ENABLED;
        }
        if is_sel {
            ans_st |= ST_SELECTED;
        }
        tree.push_child(
            NID_LINE_ANS_BASE + row as u32,
            NID_SHEET_SCROLL,
            Role::Button,
            ans_st,
            layout::line_ans_rect(row),
            &ans_lbl,
            &ev.display,
        );
    }

    // 4. Bottom Path Input, Utility Buttons, Summary & Status (5 nodes: 3 interactive + 2 labels)
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Sheet File Path (.numpad.json)",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );
    tree.button(NID_COPY_ALL, layout::copy_all_rect(), "Copy All Answers", true, false);
    tree.button(NID_INSERT_SUM, layout::insert_sum_rect(), "Insert Running Sum", true, false);
    tree.label_val(NID_SUMMARY, layout::summary_rect(), "Sheet Summary", &doc.summary_text());
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn apply_sheet_scroll(doc: &mut NumPadDoc, arg: &str) -> bool {
    let s = arg.trim();
    let max_scroll = doc.lines.len().saturating_sub(VISIBLE_ROWS);
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") {
        doc.scroll_by(-3, VISIBLE_ROWS);
        true
    } else if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") {
        doc.scroll_by(3, VISIBLE_ROWS);
        true
    } else if s.eq_ignore_ascii_case("page_up") {
        doc.scroll_by(-(VISIBLE_ROWS as i32), VISIBLE_ROWS);
        true
    } else if s.eq_ignore_ascii_case("page_down") {
        doc.scroll_by(VISIBLE_ROWS as i32, VISIBLE_ROWS);
        true
    } else if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("home") {
        doc.scroll_top = 0;
        true
    } else if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.scroll_top = max_scroll;
        true
    } else if let Ok(delta) = s.parse::<i32>() {
        doc.scroll_by(delta, VISIBLE_ROWS);
        true
    } else {
        false
    }
}

fn exec_app_command(
    doc: &mut NumPadDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> (SemanticOutcome, Option<String>) {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return (SemanticOutcome::Unsupported, None);
    }
    let ts = now_ms();
    let mut copied: Option<String> = None;

    let outcome = if verb_eq(verb, "preset") {
        let a = args.trim();
        let idx = if a.eq_ignore_ascii_case("mix") {
            Some(0)
        } else if a.eq_ignore_ascii_case("budget") {
            Some(1)
        } else if a.eq_ignore_ascii_case("dev") || a.eq_ignore_ascii_case("devkit") {
            Some(2)
        } else if a.eq_ignore_ascii_case("units") {
            Some(3)
        } else {
            a.parse::<usize>().ok().filter(|&i| i < PRESET_COUNT)
        };
        if let Some(i) = idx {
            doc.load_preset(i);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "eval") {
        let expr = args.trim();
        if expr.is_empty() {
            SemanticOutcome::Unsupported
        } else {
            let ev = doc.eval_ad_hoc(expr);
            if ev.kind == AnswerKind::Error {
                doc.status = format!("Eval error: {}", ev.display);
                doc.sem_log.log_error(ts, NID_APP_CTL, "eval", expr, &ev.display);
            } else if ev.display.is_empty() {
                doc.status = format!("Eval: {expr}");
            } else {
                doc.status = format!("Eval: {expr} => {}", ev.display);
            }
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "line.set") {
        let idx1 = parse_kv_arg(args, "idx").and_then(|s| s.parse::<usize>().ok());
        let expr = parse_kv_arg(args, "expr");
        match (idx1, expr) {
            (Some(i), Some(e)) if i >= 1 && i <= doc.lines.len() => {
                doc.set_line_text(i - 1, e);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "line.add") {
        doc.add_line_after_selected(args.trim());
        SemanticOutcome::Ok
    } else if verb_eq(verb, "line.select") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("up") || a.eq_ignore_ascii_case("prev") {
            doc.move_selection(-1);
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("down") || a.eq_ignore_ascii_case("next") {
            doc.move_selection(1);
            SemanticOutcome::Ok
        } else if let Ok(i) = a.parse::<usize>() {
            if i >= 1 && i <= doc.lines.len() {
                doc.select_line(i - 1);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::Unsupported
            }
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "line.dup") {
        doc.duplicate_selected_line();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "line.delete") {
        doc.delete_selected_line();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "line.move") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("up") {
            doc.move_line_up();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("down") {
            doc.move_line_down();
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "var.set") {
        let a = args.trim();
        if let Some(eq_pos) = a.find('=') {
            let name = a[..eq_pos].trim();
            let rhs = a[eq_pos + 1..].trim();
            if name.is_empty() || rhs.is_empty() {
                SemanticOutcome::Unsupported
            } else {
                let def_line = format!("{name} = {rhs}");
                // Update existing assignment line if found, else append after selection
                let existing = doc.lines.iter().position(|l| {
                    l.split_once('=')
                        .map(|(lhs, _)| lhs.trim().eq_ignore_ascii_case(name))
                        .unwrap_or(false)
                });
                if let Some(idx) = existing {
                    doc.set_line_text(idx, &def_line);
                } else {
                    doc.add_line_after_selected(&def_line);
                }
                SemanticOutcome::Ok
            }
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "vars") {
        if doc.vars.is_empty() {
            doc.status = String::from("Vars: (none)");
        } else {
            let mut s = String::from("Vars: ");
            for (i, (k, v)) in doc.vars.iter().enumerate() {
                if i > 0 {
                    s.push_str(", ");
                }
                s.push_str(&format!("{k}={}", v.format_display()));
            }
            doc.status = s;
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "convert") {
        let expr = args.trim();
        if expr.is_empty() {
            SemanticOutcome::Unsupported
        } else {
            doc.add_line_after_selected(expr);
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "snippet") {
        match args.trim().parse::<usize>() {
            Ok(i) if i < SNIPPET_COUNT => {
                doc.insert_snippet(i);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        }
    } else if verb_eq(verb, "sum") {
        doc.add_line_after_selected("sum");
        SemanticOutcome::Ok
    } else if verb_eq(verb, "css_base") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("cycle") {
            doc.cycle_css_base();
            SemanticOutcome::Ok
        } else if let Some(v) = parse_adjust_delta(a, doc.css_base_px, 2, 8, 32) {
            doc.set_css_base(v);
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "scroll") {
        if apply_sheet_scroll(doc, args) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "clear") {
        doc.clear_sheet();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "copy") {
        let a = args.trim();
        if a.is_empty() || a.eq_ignore_ascii_case("selected") {
            copied = doc.copy_selected_answer();
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("all") {
            copied = Some(doc.copy_all_answers());
            SemanticOutcome::Ok
        } else if let Some(idx_s) = parse_kv_arg(a, "idx") {
            match idx_s.parse::<usize>() {
                Ok(i) if i >= 1 && i <= doc.lines.len() => {
                    copied = doc.copy_line_answer(i - 1);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "undo") {
        doc.undo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "redo") {
        doc.redo();
        SemanticOutcome::Ok
    } else if verb_eq(verb, "path") {
        let p = args.trim();
        if p.is_empty() {
            SemanticOutcome::Unsupported
        } else {
            doc.file_path = String::from(p);
            doc.status = format!("File path set: {}", doc.file_path);
            SemanticOutcome::Ok
        }
    } else if verb_eq(verb, "save") {
        if let Err(e) = doc.save_json_to_fs(fs) {
            doc.status = format!("Save failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "load") {
        if let Err(e) = doc.load_json_from_fs(fs) {
            doc.status = format!("Load failed: {e}");
        }
        SemanticOutcome::Ok
    } else if verb_eq(verb, "export") {
        let a = args.trim();
        if a.eq_ignore_ascii_case("md") || a.eq_ignore_ascii_case("markdown") {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("MD export failed: {e}");
            }
            SemanticOutcome::Ok
        } else if a.eq_ignore_ascii_case("txt") || a.eq_ignore_ascii_case("text") {
            if let Err(e) = doc.export_plain_text_to_fs(fs) {
                doc.status = format!("TXT export failed: {e}");
            }
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        }
    } else if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): preset, eval, line.*, var.set, vars, convert, snippet, sum, css_base, scroll, copy, save, load, export, schema, status",
            COMMANDS.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: numpadpro v{} ({} cmds, {} bytes)",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        SemanticOutcome::Ok
    } else if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} | line #{}/{} | css {}px",
            doc.title,
            doc.summary_text(),
            doc.selected_line + 1,
            doc.lines.len(),
            doc.css_base_px
        );
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    };

    if outcome == SemanticOutcome::Ok {
        doc.sem_log
            .log_cmd(ts, LogActor::Agent, 0, verb, "NumPad Pro Control", args);
    } else {
        doc.sem_log
            .log_error(ts, NID_APP_CTL, "cmd.reject", verb, args);
    }
    (outcome, copied)
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `NumPadDoc` and `FsBackend`.
/// Handles all 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
/// Returns `(SemanticOutcome, Option<String>)` where the optional `String` carries text
/// to mirror onto the OS clipboard when a copy action occurred.
pub fn handle_semantic_act(
    doc: &mut NumPadDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> (SemanticOutcome, Option<String>) {
    // 0. Reserved root Command/Action Controller (`NID_APP_CTL = 1`)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(raw) | SemanticAction::SetValue(raw) => {
                exec_app_command(doc, fs, raw)
            }
            SemanticAction::Invoke => exec_app_command(doc, fs, "status"),
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Toggle);

    if (NID_PRESET_BASE..NID_PRESET_BASE + PRESET_COUNT as u32).contains(&node_id) {
        if is_click {
            doc.load_preset((node_id - NID_PRESET_BASE) as usize);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if (NID_SNIPPET_BASE..NID_SNIPPET_BASE + SNIPPET_COUNT as u32).contains(&node_id) {
        if is_click {
            doc.insert_snippet((node_id - NID_SNIPPET_BASE) as usize);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    if node_id == NID_SHEET_SCROLL {
        return match action {
            SemanticAction::Scroll(arg) => {
                if apply_sheet_scroll(doc, arg) {
                    (SemanticOutcome::Ok, None)
                } else {
                    (SemanticOutcome::Unsupported, None)
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::Sheet;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        };
    }

    if (NID_LINE_EXPR_BASE..NID_LINE_EXPR_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let row = (node_id - NID_LINE_EXPR_BASE) as usize;
        let line_idx = doc.scroll_top + row;
        if line_idx >= doc.lines.len() {
            return (SemanticOutcome::NotFound, None);
        }
        match action {
            SemanticAction::SetValue(text) => {
                doc.set_line_text(line_idx, text);
                return (SemanticOutcome::Ok, None);
            }
            SemanticAction::Scroll(arg) => {
                if apply_sheet_scroll(doc, arg) {
                    return (SemanticOutcome::Ok, None);
                }
                return (SemanticOutcome::Unsupported, None);
            }
            SemanticAction::Focus | SemanticAction::Select | SemanticAction::Invoke => {
                doc.select_line(line_idx);
                return (SemanticOutcome::Ok, None);
            }
            _ => return (SemanticOutcome::Unsupported, None),
        }
    }

    if (NID_LINE_ANS_BASE..NID_LINE_ANS_BASE + VISIBLE_ROWS as u32).contains(&node_id) {
        let row = (node_id - NID_LINE_ANS_BASE) as usize;
        let line_idx = doc.scroll_top + row;
        if line_idx >= doc.lines.len() {
            return (SemanticOutcome::NotFound, None);
        }
        if is_click {
            let copied = doc.copy_line_answer(line_idx);
            return (SemanticOutcome::Ok, copied);
        }
        if matches!(action, SemanticAction::Focus) {
            doc.select_line(line_idx);
            return (SemanticOutcome::Ok, None);
        }
        return (SemanticOutcome::Unsupported, None);
    }

    match node_id {
        NID_UNDO if is_click => {
            doc.undo();
            (SemanticOutcome::Ok, None)
        }
        NID_REDO if is_click => {
            doc.redo();
            (SemanticOutcome::Ok, None)
        }
        NID_ADD_LINE if is_click => {
            doc.add_line_after_selected("");
            (SemanticOutcome::Ok, None)
        }
        NID_CLEAR if is_click => {
            doc.clear_sheet();
            (SemanticOutcome::Ok, None)
        }
        NID_COPY_SEL if is_click => {
            let copied = doc.copy_selected_answer();
            (SemanticOutcome::Ok, copied)
        }
        NID_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_json_to_fs(fs) {
                doc.status = format!("Save failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_json_from_fs(fs) {
                doc.status = format!("Load failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_EXPORT_MD if is_click => {
            if let Err(e) = doc.export_markdown_to_fs(fs) {
                doc.status = format!("MD export failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_EXPORT_TXT if is_click => {
            if let Err(e) = doc.export_plain_text_to_fs(fs) {
                doc.status = format!("TXT export failed: {e}");
            }
            (SemanticOutcome::Ok, None)
        }
        NID_CSS_BASE => match action {
            SemanticAction::Invoke | SemanticAction::Toggle | SemanticAction::Select => {
                doc.cycle_css_base();
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Adjust(arg) | SemanticAction::SetValue(arg) => {
                match parse_adjust_delta(arg, doc.css_base_px, 2, 8, 32) {
                    Some(v) => {
                        doc.set_css_base(v);
                        (SemanticOutcome::Ok, None)
                    }
                    None => (SemanticOutcome::Unsupported, None),
                }
            }
            SemanticAction::Focus => (SemanticOutcome::Ok, None),
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_DUP_LINE if is_click => {
            doc.duplicate_selected_line();
            (SemanticOutcome::Ok, None)
        }
        NID_DEL_LINE if is_click => {
            doc.delete_selected_line();
            (SemanticOutcome::Ok, None)
        }
        NID_MOVE_UP if is_click => {
            doc.move_line_up();
            (SemanticOutcome::Ok, None)
        }
        NID_MOVE_DOWN if is_click => {
            doc.move_line_down();
            (SemanticOutcome::Ok, None)
        }
        NID_SCROLL_UP if is_click => {
            doc.scroll_by(-3, VISIBLE_ROWS);
            (SemanticOutcome::Ok, None)
        }
        NID_SCROLL_DOWN if is_click => {
            doc.scroll_by(3, VISIBLE_ROWS);
            (SemanticOutcome::Ok, None)
        }
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.file_path = String::from(val.trim());
                doc.focus = FocusField::FilePath;
                doc.status = format!("File path set: {}", doc.file_path);
                (SemanticOutcome::Ok, None)
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                (SemanticOutcome::Ok, None)
            }
            _ => (SemanticOutcome::Unsupported, None),
        },
        NID_COPY_ALL if is_click => {
            let text = doc.copy_all_answers();
            (SemanticOutcome::Ok, Some(text))
        }
        NID_INSERT_SUM if is_click => {
            doc.add_line_after_selected("sum");
            (SemanticOutcome::Ok, None)
        }
        NID_SUMMARY | NID_STATUS => (SemanticOutcome::Unsupported, None),
        _ => (SemanticOutcome::NotFound, None),
    }
}
