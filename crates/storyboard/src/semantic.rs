//! StoryBoard Pro — OS-Native Semantic Control v3 tree builder, command schema, and `OP_SEMANTIC_ACT` router.
//! Exposes complete storyboard panels, sketch canvas (`Role::Canvas`), timing slider (`Role::Slider`),
//! scrollable board strip (`Role::ScrollArea` + `parent_id`), and `NID_APP_CTL` (`id = 1`) Command Controller.

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND, CAP_INVOKE, CAP_SCROLL,
    CAP_SET_VALUE, CAP_TOGGLE, ST_CHECKED, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_SELECTED,
    ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::{
    StoryboardDocument, DEFAULT_EDL_PATH, DEFAULT_GIF_PATH, DEFAULT_PDF_PATH, DEFAULT_SHEET_PATH,
    MAX_BOARDS,
};
use crate::layout::{self, CANVAS_RECT, MAX_VISIBLE_BOARDS, STATUS_RECT};
use crate::model::{
    format_runtime_ds, AspectRatio, CameraMove, FocusField, ShotType, Tool, BRUSH_SIZES,
    MAX_DURATION_DS, MIN_DURATION_DS, SWATCHES, SWATCH_COUNT,
};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_NEW: u32 = 10;
pub const NID_SAVE: u32 = 11;
pub const NID_LOAD: u32 = 12;
pub const NID_EXPORT_PDF: u32 = 13;
pub const NID_EXPORT_GIF: u32 = 14;
pub const NID_EXPORT_EDL: u32 = 15;
pub const NID_EXPORT_SHEET: u32 = 16;
pub const NID_UNDO: u32 = 17;
pub const NID_REDO: u32 = 18;
pub const NID_GRID: u32 = 19;
pub const NID_ONION: u32 = 20;
pub const NID_ASPECT_BASE: u32 = 21; // 21..=23 (16:9, 2.39:1, 9:16)
pub const NID_RELOAD_DEMO: u32 = 24;
pub const NID_CLEAR_BOARD: u32 = 25;
pub const NID_PLAY_PAUSE: u32 = 26;

pub const NID_TOOL_BASE: u32 = 30; // 30..=36 (7 tools)
pub const NID_BRUSH_BASE: u32 = 37; // 37..=39 (2px, 4px, 8px)
pub const NID_SWATCH_BASE: u32 = 40; // 40..=47 (8 swatches)

pub const NID_SHOT_BASE: u32 = 50; // 50..=54 (WS, MS, CU, ECU, OTS)
pub const NID_CAM_BASE: u32 = 55; // 55..=60 (Static, Pan L, Pan R, Tilt Up, Zoom In, Dolly)
pub const NID_DUR_DEC: u32 = 61;
pub const NID_DUR_VAL: u32 = 62;
pub const NID_DUR_INC: u32 = 63;
pub const NID_LOOP: u32 = 64;
pub const NID_ACTION_INPUT: u32 = 65;
pub const NID_DIALOGUE_INPUT: u32 = 66;
pub const NID_PATH_INPUT: u32 = 67;

pub const NID_PREV_BOARD: u32 = 70;
pub const NID_NEXT_BOARD: u32 = 71;
pub const NID_ADD_BOARD: u32 = 72;
pub const NID_DUP_BOARD: u32 = 73;
pub const NID_MOVE_LEFT: u32 = 74;
pub const NID_MOVE_RIGHT: u32 = 75;
pub const NID_DEL_BOARD: u32 = 76;
pub const NID_STRIP_LEFT: u32 = 77;
pub const NID_STRIP_RIGHT: u32 = 78;
pub const NID_BOARD_STRIP: u32 = 79;
pub const NID_BOARD_CARD_BASE: u32 = 80; // 80..=85 (up to 6 visible board cards, children of NID_BOARD_STRIP)

pub const NID_CANVAS: u32 = 120;
pub const NID_STATUS: u32 = 121;

/// Complete declarative Semantic Control v3 command surface for StoryBoard Pro.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec { verb: "new", args: "", summary: "Create new blank storyboard" },
    CommandSpec { verb: "demo", args: "", summary: "Reload 6-board Dawn Signal showcase" },
    CommandSpec { verb: "title", args: "<TEXT>", summary: "Set sequence project title" },
    CommandSpec { verb: "tool", args: "<pencil|marker|line|rect|ellipse|arrow|eraser>", summary: "Select sketch tool" },
    CommandSpec { verb: "brush", args: "<2|4|8|inc|dec>", summary: "Set brush thickness in px" },
    CommandSpec { verb: "ink", args: "<0..7|name>", summary: "Select ink/wash swatch" },
    CommandSpec { verb: "draw", args: "<op> <x0 y0 x1 y1 ...>", summary: "Draw vector stroke on active board" },
    CommandSpec { verb: "clear", args: "", summary: "Clear artwork on active board" },
    CommandSpec { verb: "undo", args: "", summary: "Undo last edit" },
    CommandSpec { verb: "redo", args: "", summary: "Redo undone edit" },
    CommandSpec { verb: "grid", args: "<on|off|toggle>", summary: "Toggle Rule-of-Thirds overlay" },
    CommandSpec { verb: "onion", args: "<on|off|toggle>", summary: "Toggle onion skin prev board" },
    CommandSpec { verb: "aspect", args: "<16:9|2.39:1|9:16>", summary: "Switch cinema aspect mask" },
    CommandSpec { verb: "shot", args: "<ws|ms|cu|ecu|ots>", summary: "Set board shot type" },
    CommandSpec { verb: "camera", args: "<static|pan_l|pan_r|tilt_up|zoom_in|dolly>", summary: "Set board camera move" },
    CommandSpec { verb: "duration", args: "<2.5s|35ds|+5|-5|inc|dec>", summary: "Set or adjust board timing" },
    CommandSpec { verb: "action", args: "<TEXT>", summary: "Set board action notes" },
    CommandSpec { verb: "dialogue", args: "<TEXT>", summary: "Set board dialogue notes" },
    CommandSpec { verb: "board", args: "<select|next|prev|add|dup|del|left|right> [idx]", summary: "Manage storyboard panels" },
    CommandSpec { verb: "strip.scroll", args: "<left|right|home|end|+N|-N>", summary: "Scroll board strip timeline" },
    CommandSpec { verb: "play", args: "<on|off|toggle>", summary: "Play or pause animatic" },
    CommandSpec { verb: "loop", args: "<on|off|toggle>", summary: "Toggle animatic loop mode" },
    CommandSpec { verb: "path", args: "<FILE_PATH>", summary: "Set .sboard.json project path" },
    CommandSpec { verb: "save", args: "[path=<P>]", summary: "Save project to .sboard.json" },
    CommandSpec { verb: "load", args: "[path=<P>]", summary: "Load project from .sboard.json" },
    CommandSpec { verb: "export", args: "<pdf|gif|edl|sheet|all>", summary: "Export PDF, GIF, EDL, or PNG sheet" },
    CommandSpec { verb: "help", args: "", summary: "List available commands in status" },
    CommandSpec { verb: "schema", args: "", summary: "Report Semantic v3 schema summary" },
    CommandSpec { verb: "status", args: "", summary: "Refresh sequence & board summary" },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for StoryBoard Pro.
pub fn schema_json(doc: &StoryboardDocument) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("storyboard", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

fn push_checkbox_sv(tree: &mut SemanticTree, id: u32, rect: gui_core::Rect, label: &str, checked: bool) {
    let mut st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_TOGGLE | CAP_SET_VALUE;
    if checked {
        st |= ST_CHECKED;
    }
    tree.push(id, Role::Checkbox, st, rect, label, "");
}

/// Build the bounded (`<= 96` nodes, ~71 interactive controls) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &StoryboardDocument) -> SemanticTree {
    let mut tree = SemanticTree::new();
    let cur = doc.current();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let ctl_summary = format!(
        "{} | B{}/{} {} {} | {} | {}",
        doc.title,
        doc.current_board + 1,
        doc.boards.len(),
        cur.shot_type.code(),
        cur.duration_text(),
        if doc.playing { "PLAY" } else { "PAUSE" },
        doc.status
    );
    tree.app_control(layout::app_control_rect(), "StoryBoard Pro Control", &ctl_summary);

    // 1. Top Toolbar (17 interactive controls)
    tree.button(NID_NEW, layout::new_btn_rect(), "New Storyboard", true, false);
    tree.button(NID_SAVE, layout::save_btn_rect(), "Save Project (.sboard.json)", true, false);
    tree.button(NID_LOAD, layout::load_btn_rect(), "Load Project (.sboard.json)", true, false);
    tree.button(NID_EXPORT_PDF, layout::export_pdf_rect(), "Export PDF 1.4 Sheet", true, false);
    tree.button(NID_EXPORT_GIF, layout::export_gif_rect(), "Export Animatic GIF89a", true, false);
    tree.button(NID_EXPORT_EDL, layout::export_edl_rect(), "Export CMX 3600 EDL", true, false);
    tree.button(NID_EXPORT_SHEET, layout::export_sheet_rect(), "Export PNG Contact Sheet", true, false);

    tree.button(NID_UNDO, layout::undo_rect(), "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(NID_REDO, layout::redo_rect(), "Redo (Ctrl+Y)", doc.can_redo(), false);

    push_checkbox_sv(&mut tree, NID_GRID, layout::grid_rect(), "Rule-of-Thirds Grid (G)", doc.rule_of_thirds);
    push_checkbox_sv(&mut tree, NID_ONION, layout::onion_rect(), "Onion Skin Prev Board (O)", doc.onion_skin);

    for (i, asp) in AspectRatio::ALL.iter().copied().enumerate() {
        let lbl = format!("Aspect Ratio {}", asp.label());
        tree.button(
            NID_ASPECT_BASE + i as u32,
            layout::aspect_rect(i),
            &lbl,
            true,
            doc.aspect == asp,
        );
    }

    tree.button(NID_RELOAD_DEMO, layout::reload_demo_rect(), "Reload Dawn Signal Demo", true, false);
    tree.button(NID_CLEAR_BOARD, layout::clear_board_rect(), "Clear Current Board", true, false);
    let play_lbl = if doc.playing {
        "Pause Animatic (Space)"
    } else {
        "Play Animatic (Space)"
    };
    let mut play_st = ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_INVOKE | CAP_TOGGLE;
    if doc.playing {
        play_st |= ST_SELECTED;
    }
    tree.push(NID_PLAY_PAUSE, Role::Button, play_st, layout::play_rect(), play_lbl, "");

    // 2. Left Tool & Ink Rail (18 interactive controls)
    for (i, tool) in Tool::ALL.iter().copied().enumerate() {
        let lbl = format!("Tool: {} ({})", tool.name(), tool.shortcut());
        tree.button(
            NID_TOOL_BASE + i as u32,
            layout::tool_rect(i),
            &lbl,
            true,
            doc.tool == tool,
        );
    }
    for (i, &sz) in BRUSH_SIZES.iter().enumerate() {
        let lbl = format!("Brush Size {}px", sz);
        tree.button(
            NID_BRUSH_BASE + i as u32,
            layout::brush_size_rect(i),
            &lbl,
            true,
            doc.thickness_idx == i,
        );
    }
    for (i, sw) in SWATCHES.iter().enumerate() {
        let lbl = format!("Ink Swatch {}: {}", i + 1, sw.name);
        tree.button(
            NID_SWATCH_BASE + i as u32,
            layout::swatch_rect(i),
            &lbl,
            true,
            doc.color_idx as usize == i,
        );
    }

    // 3. Right Shot & Directing Inspector (18 interactive controls)
    for (i, st) in ShotType::ALL.iter().copied().enumerate() {
        let lbl = format!("Shot Type: {} ({})", st.code(), st.full_name());
        tree.button(
            NID_SHOT_BASE + i as u32,
            layout::shot_type_rect(i),
            &lbl,
            true,
            cur.shot_type == st,
        );
    }
    for (i, cm) in CameraMove::ALL.iter().copied().enumerate() {
        let lbl = format!("Camera Move: {}", cm.label());
        tree.button(
            NID_CAM_BASE + i as u32,
            layout::camera_move_rect(i),
            &lbl,
            true,
            cur.camera_move == cm,
        );
    }
    tree.button(
        NID_DUR_DEC,
        layout::duration_dec_rect(),
        "Decrease Duration (-0.5s)",
        cur.duration_ds > MIN_DURATION_DS,
        false,
    );
    tree.push(
        NID_DUR_VAL,
        Role::Slider,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_ADJUST | CAP_SET_VALUE | CAP_INVOKE,
        layout::duration_val_rect(),
        "Board Duration",
        &cur.duration_text(),
    );
    tree.button(
        NID_DUR_INC,
        layout::duration_inc_rect(),
        "Increase Duration (+0.5s)",
        cur.duration_ds < MAX_DURATION_DS,
        false,
    );
    push_checkbox_sv(&mut tree, NID_LOOP, layout::loop_rect(), "Loop Animatic", doc.loop_playback);
    tree.textbox(
        NID_ACTION_INPUT,
        layout::action_input_rect(),
        "Action Notes",
        &cur.action,
        doc.focus == FocusField::Action,
    );
    tree.textbox(
        NID_DIALOGUE_INPUT,
        layout::dialogue_input_rect(),
        "Dialogue Notes",
        &cur.dialogue,
        doc.focus == FocusField::Dialogue,
    );
    tree.textbox(
        NID_PATH_INPUT,
        layout::path_input_rect(),
        "Project File Path",
        &doc.file_path,
        doc.focus == FocusField::FilePath,
    );

    // 4. Bottom Board Strip Timeline (9 buttons + ScrollArea + up to 6 visible board cards)
    tree.button(NID_PREV_BOARD, layout::prev_board_rect(), "Previous Board", doc.boards.len() > 1, false);
    tree.button(NID_NEXT_BOARD, layout::next_board_rect(), "Next Board", doc.boards.len() > 1, false);
    tree.button(NID_ADD_BOARD, layout::add_board_rect(), "Add Blank Board", doc.boards.len() < MAX_BOARDS, false);
    tree.button(NID_DUP_BOARD, layout::dup_board_rect(), "Duplicate Board", doc.boards.len() < MAX_BOARDS, false);
    tree.button(NID_MOVE_LEFT, layout::move_left_rect(), "Move Board Left", doc.current_board > 0, false);
    tree.button(
        NID_MOVE_RIGHT,
        layout::move_right_rect(),
        "Move Board Right",
        doc.current_board + 1 < doc.boards.len(),
        false,
    );
    tree.button(NID_DEL_BOARD, layout::del_board_rect(), "Delete Board", doc.boards.len() > 1, false);
    tree.button(
        NID_STRIP_LEFT,
        layout::strip_scroll_left_rect(),
        "Scroll Strip Left",
        doc.strip_scroll > 0,
        false,
    );
    tree.button(
        NID_STRIP_RIGHT,
        layout::strip_scroll_right_rect(),
        "Scroll Strip Right",
        doc.strip_scroll + MAX_VISIBLE_BOARDS < doc.boards.len(),
        false,
    );

    let vis = doc.visible_board_count();
    let strip_val = format!(
        "Boards {}-{} of {} (TRT {})",
        doc.strip_scroll + 1,
        doc.strip_scroll + vis,
        doc.boards.len(),
        format_runtime_ds(doc.total_duration_ds())
    );
    tree.scrollarea(
        NID_BOARD_STRIP,
        layout::board_strip_rect(),
        "Board Strip Timeline",
        &strip_val,
    );

    for slot in 0..vis {
        let bidx = doc.strip_scroll + slot;
        let b = &doc.boards[bidx];
        let lbl = format!("Board #{:02} ({})", bidx + 1, b.shot_type.code());
        let val = format!(
            "{} | {} | {} strokes",
            b.camera_move.label(),
            b.duration_text(),
            b.strokes.len()
        );
        tree.list_item_in(
            NID_BOARD_CARD_BASE + slot as u32,
            NID_BOARD_STRIP,
            layout::board_card_rect(slot),
            &lbl,
            &val,
            doc.current_board == bidx,
        );
    }

    // 5. Center Storyboard Canvas (`Role::Canvas`) & Status Bar (2 nodes)
    let canvas_val = format!(
        "B{}/{} [{} {} {}] | {} | TRT {} | {} strokes | Grid:{} Onion:{}",
        doc.current_board + 1,
        doc.boards.len(),
        cur.shot_type.code(),
        cur.camera_move.label(),
        cur.duration_text(),
        doc.aspect.label(),
        format_runtime_ds(doc.total_duration_ds()),
        cur.strokes.len(),
        if doc.rule_of_thirds { "ON" } else { "OFF" },
        if doc.onion_skin { "ON" } else { "OFF" },
    );
    let mut canvas_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SCROLL
        | CAP_SET_VALUE
        | CAP_INVOKE;
    if doc.focus == FocusField::None {
        canvas_st |= ST_FOCUSED;
    }
    tree.push(
        NID_CANVAS,
        Role::Canvas,
        canvas_st,
        CANVAS_RECT,
        "Storyboard Canvas",
        &canvas_val,
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn parse_bool_arg(s: &str) -> Option<bool> {
    let t = s.trim();
    if verb_eq(t, "on") || verb_eq(t, "true") || t == "1" || verb_eq(t, "yes") {
        Some(true)
    } else if verb_eq(t, "off") || verb_eq(t, "false") || t == "0" || verb_eq(t, "no") {
        Some(false)
    } else {
        None
    }
}

fn parse_swatch_arg(s: &str) -> Option<usize> {
    let t = s.trim();
    if let Ok(idx) = t.parse::<usize>() {
        return (idx < SWATCH_COUNT).then_some(idx);
    }
    SWATCHES.iter().position(|sw| {
        sw.name.eq_ignore_ascii_case(t)
            || (t.eq_ignore_ascii_case("red") && sw.name.eq_ignore_ascii_case("Action Red"))
            || (t.eq_ignore_ascii_case("blue") && sw.name.eq_ignore_ascii_case("Blueprint Blue"))
            || (t.eq_ignore_ascii_case("cyan") && sw.name.eq_ignore_ascii_case("Sky Cyan"))
            || (t.eq_ignore_ascii_case("amber") && sw.name.eq_ignore_ascii_case("Highlight Amber"))
            || (t.eq_ignore_ascii_case("white") && sw.name.eq_ignore_ascii_case("Paper White"))
    })
}

fn handle_duration_adjust(doc: &mut StoryboardDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let cur = doc.current().duration_ds as i32;
    if let Some(next) = parse_adjust_delta(s, cur, 5, MIN_DURATION_DS as i32, MAX_DURATION_DS as i32)
    {
        doc.set_duration_ds(next as u16);
        return SemanticOutcome::Ok;
    }
    if let Some(ds) = StoryboardDocument::parse_duration_str(s) {
        doc.set_duration_ds(ds);
        return SemanticOutcome::Ok;
    }
    doc.status = format!("Invalid duration '{s}'");
    SemanticOutcome::Unsupported
}

fn handle_strip_scroll(doc: &mut StoryboardDocument, raw: &str) -> SemanticOutcome {
    let s = raw.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    let max_scroll = doc.boards.len().saturating_sub(MAX_VISIBLE_BOARDS);
    if verb_eq(s, "left") || verb_eq(s, "up") || verb_eq(s, "prev") {
        if max_scroll > 0 {
            doc.scroll_strip(-1);
        } else {
            doc.prev_board();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "right") || verb_eq(s, "down") || verb_eq(s, "next") {
        if max_scroll > 0 {
            doc.scroll_strip(1);
        } else {
            doc.next_board();
        }
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_up") || verb_eq(s, "pageup") {
        doc.scroll_strip(-(MAX_VISIBLE_BOARDS as i32));
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "page_down") || verb_eq(s, "pagedown") {
        doc.scroll_strip(MAX_VISIBLE_BOARDS as i32);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "home") || verb_eq(s, "top") || verb_eq(s, "first") {
        doc.strip_scroll = 0;
        doc.select_board(0);
        return SemanticOutcome::Ok;
    }
    if verb_eq(s, "end") || verb_eq(s, "bottom") || verb_eq(s, "last") {
        doc.strip_scroll = max_scroll;
        let last = doc.boards.len().saturating_sub(1);
        doc.select_board(last);
        return SemanticOutcome::Ok;
    }
    if let Some(v) = parse_adjust_delta(s, doc.strip_scroll as i32, 1, 0, max_scroll as i32) {
        doc.strip_scroll = v.max(0) as usize;
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

/// Execute a Semantic Control v3 command string against `StoryboardDocument` and `FsBackend`.
pub fn execute_command(
    doc: &mut StoryboardDocument,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "new") {
        doc.new_blank_project();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "new", "storyboard", "1 board");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "demo") {
        doc.reload_showcase();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "demo", "storyboard", "6 boards");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "title") {
        let t = args.trim().trim_matches('"');
        if t.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.set_title(t);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "title", "project", t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "tool") {
        let (tok, _) = parse_command_line(args);
        let Some(tool) = Tool::from_name(tok) else {
            doc.sem_log.log_error(0, NID_APP_CTL, "cmd.tool", tok, "unknown tool");
            return SemanticOutcome::Unsupported;
        };
        doc.set_tool(tool);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "tool", tool.name(), "ok");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "brush") {
        let a = args.trim().strip_suffix("px").unwrap_or(args.trim()).trim();
        if verb_eq(a, "inc") || a == "+" {
            doc.step_thickness(1);
        } else if verb_eq(a, "dec") || a == "-" {
            doc.step_thickness(-1);
        } else if let Ok(px) = a.parse::<u8>() {
            match BRUSH_SIZES.iter().position(|&sz| sz == px) {
                Some(idx) => doc.set_thickness_idx(idx),
                None if (px as usize) < BRUSH_SIZES.len() => doc.set_thickness_idx(px as usize),
                None => return SemanticOutcome::Unsupported,
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "brush", "ink", &format!("{}px", doc.brush_thickness()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "ink") || verb_eq(verb, "swatch") {
        let Some(idx) = parse_swatch_arg(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_swatch(idx);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "ink", SWATCHES[idx].name, &format!("idx={}", idx));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "draw") {
        match doc.apply_canvas_command(args) {
            Ok(msg) => {
                doc.sem_log.log_cmd(0, LogActor::Agent, 0, "draw", "canvas", &msg);
                return SemanticOutcome::Ok;
            }
            Err(e) => {
                doc.status = format!("Canvas cmd error: {e}");
                doc.sem_log.log_error(0, NID_CANVAS, "cmd.draw", args, &e);
                return SemanticOutcome::Unsupported;
            }
        }
    }

    if verb_eq(verb, "clear") {
        doc.clear_current_board();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "clear", "board", &format!("B{}", doc.current_board + 1));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "undo") {
        let _ = doc.undo();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "undo", "storyboard", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "redo") {
        let _ = doc.redo();
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "redo", "storyboard", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "grid") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_rule_of_thirds();
        } else if let Some(want) = parse_bool_arg(a) {
            if doc.rule_of_thirds != want {
                doc.toggle_rule_of_thirds();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "grid", "overlay", if doc.rule_of_thirds { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "onion") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_onion_skin();
        } else if let Some(want) = parse_bool_arg(a) {
            if doc.onion_skin != want {
                doc.toggle_onion_skin();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "onion", "overlay", if doc.onion_skin { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "aspect") {
        let Some(asp) = AspectRatio::try_from_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_aspect(asp);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "aspect", "frame", asp.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "shot") {
        let Some(st) = ShotType::try_from_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_shot_type(st);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "shot", "board", st.code());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "camera") {
        let Some(cm) = CameraMove::try_from_name(args) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_camera_move(cm);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "camera", "board", cm.label());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "duration") {
        let out = handle_duration_adjust(doc, args);
        if out == SemanticOutcome::Ok {
            let d = doc.current().duration_text();
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "duration", "board", &d);
        }
        return out;
    }

    if verb_eq(verb, "action") {
        let t = args.trim().trim_matches('"');
        doc.set_action_text(t);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "action", "notes", t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "dialogue") {
        let t = args.trim().trim_matches('"');
        doc.set_dialogue_text(t);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "dialogue", "notes", t);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "board") {
        let (sub, rest) = parse_command_line(args);
        if sub.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        if verb_eq(sub, "add") || verb_eq(sub, "new") {
            doc.add_board();
        } else if verb_eq(sub, "dup") || verb_eq(sub, "duplicate") {
            doc.duplicate_board();
        } else if verb_eq(sub, "del") || verb_eq(sub, "delete") {
            let _ = doc.delete_board();
        } else if verb_eq(sub, "next") {
            doc.next_board();
        } else if verb_eq(sub, "prev") {
            doc.prev_board();
        } else if verb_eq(sub, "left") {
            let _ = doc.move_board_left();
        } else if verb_eq(sub, "right") {
            let _ = doc.move_board_right();
        } else if verb_eq(sub, "select") {
            let Ok(idx) = rest.trim().parse::<usize>() else {
                return SemanticOutcome::Unsupported;
            };
            if idx >= doc.boards.len() {
                return SemanticOutcome::Unsupported;
            }
            doc.select_board(idx);
        } else if let Ok(idx) = sub.parse::<usize>() {
            if idx >= doc.boards.len() {
                return SemanticOutcome::Unsupported;
            }
            doc.select_board(idx);
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "board", sub, &format!("B{}/{}", doc.current_board + 1, doc.boards.len()));
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "strip.scroll") {
        let out = handle_strip_scroll(doc, args);
        if out == SemanticOutcome::Ok {
            doc.sem_log.log_cmd(0, LogActor::Agent, 0, "strip.scroll", "timeline", &format!("offset={}", doc.strip_scroll));
        }
        return out;
    }

    if verb_eq(verb, "play") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_play();
        } else if let Some(want) = parse_bool_arg(a) {
            if doc.playing != want {
                doc.toggle_play();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "play", "animatic", if doc.playing { "playing" } else { "paused" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "loop") {
        let a = args.trim();
        if a.is_empty() || verb_eq(a, "toggle") {
            doc.toggle_loop();
        } else if let Some(want) = parse_bool_arg(a) {
            if doc.loop_playback != want {
                doc.toggle_loop();
            }
        } else {
            return SemanticOutcome::Unsupported;
        }
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "loop", "animatic", if doc.loop_playback { "on" } else { "off" });
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "path") {
        let p = args.trim().trim_matches('"');
        if p.is_empty() {
            return SemanticOutcome::Unsupported;
        }
        doc.file_path = String::from(p);
        doc.status = format!("Project path set to {}", doc.file_path);
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "path", "project", p);
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "save") {
        if let Some(p) = parse_kv_arg(args, "path") {
            doc.file_path = String::from(p);
        } else if !args.trim().is_empty() {
            doc.file_path = String::from(args.trim().trim_matches('"'));
        }
        let p = doc.file_path.clone();
        match doc.save_project_to_fs(fs) {
            Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "project.save", &p, &format!("{}B", n)),
            Err(e) => {
                doc.status = format!("Save failed: {e}");
                doc.sem_log.log_error(0, NID_SAVE, "project.save", &p, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "load") {
        if let Some(p) = parse_kv_arg(args, "path") {
            doc.file_path = String::from(p);
        } else if !args.trim().is_empty() {
            doc.file_path = String::from(args.trim().trim_matches('"'));
        }
        let p = doc.file_path.clone();
        match doc.load_project_from_fs(fs) {
            Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "project.load", &p, &format!("{} boards", n)),
            Err(e) => {
                doc.status = format!("Load failed: {e}");
                doc.sem_log.log_error(0, NID_LOAD, "project.load", &p, &e);
            }
        }
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "export") {
        let (fmt, _) = parse_command_line(args);
        if verb_eq(fmt, "pdf") {
            match doc.export_pdf_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.pdf", DEFAULT_PDF_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("PDF export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_PDF, "export.pdf", DEFAULT_PDF_PATH, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "gif") {
            match doc.export_gif_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.gif", DEFAULT_GIF_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("GIF export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_GIF, "export.gif", DEFAULT_GIF_PATH, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "edl") {
            match doc.export_edl_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.edl", DEFAULT_EDL_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("EDL export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_EDL, "export.edl", DEFAULT_EDL_PATH, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "sheet") || verb_eq(fmt, "png") {
            match doc.export_sheet_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.sheet", DEFAULT_SHEET_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("PNG export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_SHEET, "export.sheet", DEFAULT_SHEET_PATH, &e);
                }
            }
            return SemanticOutcome::Ok;
        }
        if verb_eq(fmt, "all") {
            let _ = doc.export_pdf_to_fs(fs);
            let _ = doc.export_gif_to_fs(fs);
            let _ = doc.export_edl_to_fs(fs);
            let _ = doc.export_sheet_to_fs(fs);
            doc.status = String::from("Exported PDF + GIF89a + CMX 3600 EDL + PNG Sheet to /home");
            doc.sem_log.log_file(0, LogActor::Agent, "export.all", "/home", "pdf+gif+edl+png");
            return SemanticOutcome::Ok;
        }
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        doc.status = String::from(
            "Cmds: new demo title tool brush ink draw clear undo redo grid onion aspect shot camera duration action dialogue board strip.scroll play loop path save load export",
        );
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "help", "storyboard", "listed");
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!("Schema v3: {} cmds, {} bytes", COMMANDS.len(), js.len());
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "schema", "storyboard", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "status") {
        let cur = doc.current();
        doc.status = format!(
            "{} | B{}/{} [{} {} {}] | TRT {} | {} | {}",
            doc.title,
            doc.current_board + 1,
            doc.boards.len(),
            cur.shot_type.code(),
            cur.camera_move.label(),
            cur.duration_text(),
            format_runtime_ds(doc.total_duration_ds()),
            doc.aspect.label(),
            if doc.playing { "PLAYING" } else { "PAUSED" }
        );
        doc.sem_log.log_cmd(0, LogActor::Agent, 0, "status", "storyboard", &doc.status.clone());
        return SemanticOutcome::Ok;
    }

    doc.sem_log.log_error(0, NID_APP_CTL, "cmd.unknown", verb, args);
    SemanticOutcome::Unsupported
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `StoryboardDocument` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut StoryboardDocument,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        // Root Command/Action Controller (NID_APP_CTL = 1)
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },

        NID_NEW if is_click => {
            doc.new_blank_project();
            SemanticOutcome::Ok
        }
        NID_SAVE if is_click => {
            let p = doc.file_path.clone();
            match doc.save_project_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "project.save", &p, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("Save failed: {e}");
                    doc.sem_log.log_error(0, NID_SAVE, "project.save", &p, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_LOAD if is_click => {
            let p = doc.file_path.clone();
            match doc.load_project_from_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "project.load", &p, &format!("{} boards", n)),
                Err(e) => {
                    doc.status = format!("Load failed: {e}");
                    doc.sem_log.log_error(0, NID_LOAD, "project.load", &p, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_PDF if is_click => {
            match doc.export_pdf_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.pdf", DEFAULT_PDF_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("PDF export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_PDF, "export.pdf", DEFAULT_PDF_PATH, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_GIF if is_click => {
            match doc.export_gif_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.gif", DEFAULT_GIF_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("GIF export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_GIF, "export.gif", DEFAULT_GIF_PATH, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_EDL if is_click => {
            match doc.export_edl_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.edl", DEFAULT_EDL_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("EDL export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_EDL, "export.edl", DEFAULT_EDL_PATH, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SHEET if is_click => {
            match doc.export_sheet_to_fs(fs) {
                Ok(n) => doc.sem_log.log_file(0, LogActor::Agent, "export.sheet", DEFAULT_SHEET_PATH, &format!("{}B", n)),
                Err(e) => {
                    doc.status = format!("PNG export failed: {e}");
                    doc.sem_log.log_error(0, NID_EXPORT_SHEET, "export.sheet", DEFAULT_SHEET_PATH, &e);
                }
            }
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_REDO if is_click => {
            doc.redo();
            SemanticOutcome::Ok
        }
        NID_GRID => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_rule_of_thirds();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if doc.rule_of_thirds != want {
                        doc.toggle_rule_of_thirds();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ONION => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_onion_skin();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if doc.onion_skin != want {
                        doc.toggle_onion_skin();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_ASPECT_BASE..NID_ASPECT_BASE + AspectRatio::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_aspect(AspectRatio::from_index((id - NID_ASPECT_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_RELOAD_DEMO if is_click => {
            doc.reload_showcase();
            SemanticOutcome::Ok
        }
        NID_CLEAR_BOARD if is_click => {
            doc.clear_current_board();
            SemanticOutcome::Ok
        }
        NID_PLAY_PAUSE if is_toggle => {
            doc.toggle_play();
            SemanticOutcome::Ok
        }
        id if (NID_TOOL_BASE..NID_TOOL_BASE + Tool::ALL.len() as u32).contains(&id) && is_click => {
            doc.set_tool(Tool::from_index((id - NID_TOOL_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_BRUSH_BASE..NID_BRUSH_BASE + BRUSH_SIZES.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_thickness_idx((id - NID_BRUSH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_SWATCH_BASE..NID_SWATCH_BASE + SWATCH_COUNT as u32).contains(&id)
            && is_click =>
        {
            doc.set_swatch((id - NID_SWATCH_BASE) as usize);
            SemanticOutcome::Ok
        }
        id if (NID_SHOT_BASE..NID_SHOT_BASE + ShotType::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_shot_type(ShotType::from_index((id - NID_SHOT_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_CAM_BASE..NID_CAM_BASE + CameraMove::ALL.len() as u32).contains(&id)
            && is_click =>
        {
            doc.set_camera_move(CameraMove::from_index((id - NID_CAM_BASE) as usize));
            SemanticOutcome::Ok
        }
        NID_DUR_DEC if is_click => {
            doc.adjust_duration_ds(-5);
            SemanticOutcome::Ok
        }
        NID_DUR_INC if is_click => {
            doc.adjust_duration_ds(5);
            SemanticOutcome::Ok
        }
        NID_DUR_VAL => match action {
            SemanticAction::Adjust(v) | SemanticAction::SetValue(v) => {
                handle_duration_adjust(doc, v)
            }
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.adjust_duration_ds(5);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOOP => match action {
            SemanticAction::Toggle | SemanticAction::Invoke => {
                doc.toggle_loop();
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(v) => match parse_bool_arg(v) {
                Some(want) => {
                    if doc.loop_playback != want {
                        doc.toggle_loop();
                    }
                    SemanticOutcome::Ok
                }
                None => SemanticOutcome::Unsupported,
            },
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_ACTION_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_action_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Action;
                doc.status = String::from("Editing Action note");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DIALOGUE_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.set_dialogue_text(v);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::Dialogue;
                doc.status = String::from("Editing Dialogue note");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PATH_INPUT => match action {
            SemanticAction::SetValue(v) => {
                doc.file_path = String::from(v.trim());
                doc.status = format!("Project path set to {}", doc.file_path);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke | SemanticAction::Select => {
                doc.focus = FocusField::FilePath;
                doc.status = String::from("Editing Project File Path");
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_PREV_BOARD if is_click => {
            doc.prev_board();
            SemanticOutcome::Ok
        }
        NID_NEXT_BOARD if is_click => {
            doc.next_board();
            SemanticOutcome::Ok
        }
        NID_ADD_BOARD if is_click => {
            doc.add_board();
            SemanticOutcome::Ok
        }
        NID_DUP_BOARD if is_click => {
            doc.duplicate_board();
            SemanticOutcome::Ok
        }
        NID_MOVE_LEFT if is_click => {
            doc.move_board_left();
            SemanticOutcome::Ok
        }
        NID_MOVE_RIGHT if is_click => {
            doc.move_board_right();
            SemanticOutcome::Ok
        }
        NID_DEL_BOARD if is_click => {
            doc.delete_board();
            SemanticOutcome::Ok
        }
        NID_STRIP_LEFT if is_click => {
            doc.scroll_strip(-1);
            SemanticOutcome::Ok
        }
        NID_STRIP_RIGHT if is_click => {
            doc.scroll_strip(1);
            SemanticOutcome::Ok
        }
        NID_BOARD_STRIP => match action {
            SemanticAction::Scroll(arg) | SemanticAction::Adjust(arg) => {
                handle_strip_scroll(doc, arg)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_BOARD_CARD_BASE..NID_BOARD_CARD_BASE + MAX_VISIBLE_BOARDS as u32).contains(&id) => {
            if let SemanticAction::Scroll(arg) = action {
                return handle_strip_scroll(doc, arg);
            }
            if !is_click && !matches!(action, SemanticAction::Focus) {
                return SemanticOutcome::Unsupported;
            }
            let slot = (id - NID_BOARD_CARD_BASE) as usize;
            let idx = doc.strip_scroll + slot;
            if idx < doc.boards.len() {
                doc.select_board(idx);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CANVAS => match action {
            SemanticAction::SetValue(cmd) | SemanticAction::Command(cmd) => {
                match doc.apply_canvas_command(cmd) {
                    Ok(_) => SemanticOutcome::Ok,
                    Err(_) => execute_command(doc, fs, cmd),
                }
            }
            SemanticAction::Scroll(arg) => handle_strip_scroll(doc, arg),
            SemanticAction::Adjust(arg) => {
                let s = arg.trim();
                if verb_eq(s, "inc") || s.starts_with('+') {
                    doc.step_thickness(1);
                    SemanticOutcome::Ok
                } else if verb_eq(s, "dec") || s.starts_with('-') {
                    doc.step_thickness(-1);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Invoke | SemanticAction::Focus | SemanticAction::Select => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STATUS => SemanticOutcome::Unsupported,
        _ => SemanticOutcome::NotFound,
    }
}
