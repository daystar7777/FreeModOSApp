//! BoardClub 4-in-1 — OS-Native Semantic Control v3 tree builder, command schema,
//! and `OP_SEMANTIC_ACT` router.
//!
//! Guarantees:
//! - Reserved `NID_APP_CTL` (`id = 1`, `Role::Command`, `CAP_COMMAND | CAP_SET_VALUE`)
//! - `<= 120` total nodes (`43..64` labeled interactive controls across all 4 games)
//! - Unique non-zero IDs, valid parent links (`NID_HIST_LIST` -> `NID_HIST_ROW_BASE..`),
//!   strictly in-bounds rects, and complete `COMMANDS` + `schema_json` (`<= 8 KiB`)
//! - Handles ALL 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
//!   `Focus`, `Scroll`, `Adjust`, `Command`).

use alloc::{format, string::String};
use app_semantic::{
    parse_adjust_delta, parse_command_line, parse_kv_arg, verb_eq, CommandSpec, LogActor, Role,
    SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
use studio_io::FsBackend;

pub use app_semantic::NID_APP_CTL;

use crate::engine::BoardClubDoc;
use crate::go::{GoAreaScore, GO_COLS};
use crate::layout::{
    self, AI_STEP_BTN_RECT, APP_CTL_RECT, BOARD_RECT, CMD_INPUT_RECT, CMD_RUN_RECT,
    COORDS_TOGGLE_RECT, DEMO_BTN_RECT, EXPORT_SGF_RECT, GUIDES_TOGGLE_RECT, HINT_BTN_RECT,
    HIST_FIRST_RECT, HIST_LAST_RECT, HIST_LIST_RECT, HIST_NEXT_RECT, HIST_PREV_RECT,
    IMPORT_SGF_RECT, LOAD_JSON_RECT, MAX_CANDIDATES, NEW_BTN_RECT, PASS_BTN_RECT,
    QUICK_STRIP_COUNT, RESIGN_BTN_RECT, RESET_STATS_RECT, SAVE_JSON_RECT, SAVE_STATS_RECT,
    SCORE_P1_RECT, SCORE_P2_RECT, STATS_LABEL_RECT, STATUS_RECT, TURN_BANNER_RECT, UNDO_BTN_RECT,
    VISIBLE_HISTORY_ROWS,
};
use crate::types::{Difficulty, FocusField, GameKind, Player};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 is reserved)
pub const NID_TAB_BASE: u32 = 10; // 10..=13 (Go, Othello, Checkers, Connect 4)
pub const NID_DIFF_BASE: u32 = 14; // 14..=17 (Easy, Normal, Hard, 2P)
pub const NID_HINT: u32 = 18;
pub const NID_UNDO: u32 = 19;
pub const NID_NEW_GAME: u32 = 20;

pub const NID_TURN_BANNER: u32 = 21;
pub const NID_TOGGLE_COORDS: u32 = 22;
pub const NID_TOGGLE_GUIDES: u32 = 23;
pub const NID_BOARD: u32 = 24;
pub const NID_QUICK_BASE: u32 = 30; // 30..=38 (9 quick-coord / drop buttons)

pub const NID_SCORE_P1: u32 = 40;
pub const NID_SCORE_P2: u32 = 41;
pub const NID_PASS: u32 = 42;
pub const NID_AI_STEP: u32 = 43;
pub const NID_DEMO: u32 = 44;
pub const NID_RESIGN: u32 = 45;

pub const NID_CAND_BASE: u32 = 50; // 50..=61 (up to 12 candidate move buttons)

pub const NID_HIST_LIST: u32 = 63; // ScrollArea parent for visible history rows
pub const NID_HIST_FIRST: u32 = 64;
pub const NID_HIST_PREV: u32 = 65;
pub const NID_HIST_NEXT: u32 = 66;
pub const NID_HIST_LAST: u32 = 67;
pub const NID_HIST_ROW_BASE: u32 = 68; // 68..=71 (up to 4 visible history entries)

pub const NID_CMD_INPUT: u32 = 74;
pub const NID_CMD_RUN: u32 = 75;
pub const NID_EXPORT_SGF: u32 = 76;
pub const NID_IMPORT_SGF: u32 = 77;
pub const NID_SAVE_JSON: u32 = 78;
pub const NID_LOAD_JSON: u32 = 79;

pub const NID_SAVE_STATS: u32 = 80;
pub const NID_RESET_STATS: u32 = 81;
pub const NID_STATS_LABEL: u32 = 82;
pub const NID_STATUS: u32 = 83;

/// Complete declarative Semantic Control v3 command surface for BoardClub 4-in-1.
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "game",
        args: "<go|othello|checkers|connect4>",
        summary: "Switch active board game",
    },
    CommandSpec {
        verb: "difficulty",
        args: "<easy|normal|hard|2p>",
        summary: "Set AI difficulty or 2P local mode",
    },
    CommandSpec {
        verb: "play",
        args: "<coord|pass>",
        summary: "Play Go or Othello coordinate move (e.g. D5)",
    },
    CommandSpec {
        verb: "drop",
        args: "<1..7>",
        summary: "Drop Connect 4 disc in column 1..7",
    },
    CommandSpec {
        verb: "move",
        args: "<from> <to>",
        summary: "Move Checkers piece (e.g. B3 C4)",
    },
    CommandSpec {
        verb: "pass",
        args: "",
        summary: "Pass turn in Go",
    },
    CommandSpec {
        verb: "candidate",
        args: "<idx>",
        summary: "Play candidate move by 0-based index",
    },
    CommandSpec {
        verb: "filter",
        args: "<A..J|0..8|clear>",
        summary: "Filter quick moves by file or column",
    },
    CommandSpec {
        verb: "hint",
        args: "",
        summary: "Compute Hard AI recommended move hint",
    },
    CommandSpec {
        verb: "ai",
        args: "",
        summary: "Execute one AI step for active player",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last move or human+AI turn pair",
    },
    CommandSpec {
        verb: "new",
        args: "",
        summary: "Start fresh match of active game",
    },
    CommandSpec {
        verb: "demo",
        args: "",
        summary: "Load tactical showcase position",
    },
    CommandSpec {
        verb: "resign",
        args: "",
        summary: "Resign active match",
    },
    CommandSpec {
        verb: "coords",
        args: "<on|off|toggle>",
        summary: "Toggle board coordinate labels",
    },
    CommandSpec {
        verb: "guides",
        args: "<on|off|toggle>",
        summary: "Toggle move and territory guides",
    },
    CommandSpec {
        verb: "history",
        args: "<first|prev|next|last|+N|-N|=N>",
        summary: "Scroll move history list",
    },
    CommandSpec {
        verb: "sgf.export",
        args: "",
        summary: "Export Go game to /home/game.sgf",
    },
    CommandSpec {
        verb: "sgf.import",
        args: "",
        summary: "Import Go game from /home/game.sgf",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save all 4 boards to .board.json",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load all 4 boards from .board.json",
    },
    CommandSpec {
        verb: "stats.save",
        args: "",
        summary: "Save club W-L-D stats to appdata",
    },
    CommandSpec {
        verb: "stats.reset",
        args: "",
        summary: "Reset club W-L-D stats",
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
        summary: "Refresh active board status summary",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for BoardClub.
pub fn schema_json(doc: &BoardClubDoc) -> String {
    let tree = build_semantic_tree(doc);
    app_semantic::format_schema_json("boardclub", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
}

/// Merge domain log entries produced inside a semantic handler into the primary logger.
#[cfg_attr(not(target_os = "none"), allow(dead_code))]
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

/// Build the bounded (`<= 120` nodes) OS-Native Semantic Control v3 Tree.
pub fn build_semantic_tree(doc: &BoardClubDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (NID_APP_CTL = 1)
    let banner = doc.board_summary_value();
    let ctl_summary = format!("{} | {} | {}", banner, doc.difficulty.label(), doc.status);
    tree.app_control(APP_CTL_RECT, "BoardClub Control", &ctl_summary);

    // 1. Top Studio Bar: 4 game tabs, 4 difficulty buttons, 3 actions (11 interactive)
    for (i, kind) in GameKind::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_TAB_BASE + i as u32,
            layout::game_tab_rect(i),
            kind.title(),
            doc.active_game == kind,
            false,
        );
    }
    for (i, diff) in Difficulty::ALL.iter().copied().enumerate() {
        tree.button(
            NID_DIFF_BASE + i as u32,
            layout::diff_btn_rect(i),
            diff.long_label(),
            true,
            doc.difficulty == diff,
        );
    }
    tree.button(
        NID_HINT,
        HINT_BTN_RECT,
        "Hint (H)",
        !doc.active_status().is_finished(),
        doc.hint.is_some(),
    );
    tree.button(NID_UNDO, UNDO_BTN_RECT, "Undo Move (U)", doc.can_undo(), false);
    tree.button(NID_NEW_GAME, NEW_BTN_RECT, "New Game (N)", true, false);

    // 2. Board Header & Primary Interactive Board Canvas (1 label + 3 interactive)
    tree.label_val(
        NID_TURN_BANNER,
        TURN_BANNER_RECT,
        doc.active_game.tab_label(),
        &banner,
    );
    tree.checkbox(
        NID_TOGGLE_COORDS,
        COORDS_TOGGLE_RECT,
        "Show Board Coordinates",
        doc.show_coords,
        true,
    );
    tree.checkbox(
        NID_TOGGLE_GUIDES,
        GUIDES_TOGGLE_RECT,
        "Show Move Guides",
        doc.show_guides,
        true,
    );

    let mut board_states = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_COMMAND
        | CAP_SET_VALUE
        | CAP_INVOKE
        | CAP_SCROLL
        | CAP_ADJUST;
    if doc.focus == FocusField::None {
        board_states |= ST_FOCUSED;
    }
    tree.push(
        NID_BOARD,
        Role::Canvas,
        board_states,
        BOARD_RECT,
        &format!("{} Board (Command: play D5 / drop 3)", doc.active_game.tab_label()),
        &banner,
    );

    // 3. Below-Board Quick Strip (9 interactive controls)
    let strip = doc.quick_strip_labels();
    for (i, &lbl) in strip.iter().enumerate().take(QUICK_STRIP_COUNT) {
        let full_lbl = match doc.active_game {
            GameKind::Connect4 if i < 7 => format!("Connect 4 {lbl}"),
            GameKind::Connect4 if i == 7 => String::from("Play Best AI Column"),
            GameKind::Connect4 => String::from("Show Column Hint"),
            GameKind::Go => format!("Filter File {lbl}"),
            _ if i < 8 => format!("Filter Column {lbl}"),
            _ => String::from("Show All Columns"),
        };
        let selected = match doc.active_game {
            GameKind::Go | GameKind::Othello | GameKind::Checkers => {
                doc.selected_col_filter == Some(i as u8)
            }
            GameKind::Connect4 => false,
        };
        tree.button(
            NID_QUICK_BASE + i as u32,
            layout::quick_strip_rect(i),
            &full_lbl,
            true,
            selected,
        );
    }

    // 4. Right Card 1: Scoreboard & Match Actions (2 labels + 4 interactive)
    let (p1_val, p2_val) = match doc.active_game {
        GameKind::Go => {
            let sc = doc.go.area_score();
            (
                format!(
                    "Area {} | Cap {}",
                    GoAreaScore::format_half(sc.black_half),
                    doc.go.black_captures
                ),
                format!(
                    "Area {} | +6.5K | Cap {}",
                    GoAreaScore::format_half(sc.white_half),
                    doc.go.white_captures
                ),
            )
        }
        GameKind::Othello => {
            let (b, w) = doc.othello.counts();
            (format!("{b} discs"), format!("{w} discs"))
        }
        GameKind::Checkers => {
            let (p1, k1, p2, k2) = doc.checkers.counts();
            (format!("{p1} pcs ({k1}K)"), format!("{p2} pcs ({k2}K)"))
        }
        GameKind::Connect4 => {
            let (r, y) = doc.connect4.disc_counts();
            (format!("{r} discs"), format!("{y} discs"))
        }
    };
    tree.label_val(NID_SCORE_P1, SCORE_P1_RECT, doc.active_game.p1_name(), &p1_val);
    tree.label_val(NID_SCORE_P2, SCORE_P2_RECT, doc.active_game.p2_name(), &p2_val);

    let pass_enabled = doc.active_game == GameKind::Go && !doc.active_status().is_finished();
    tree.button(NID_PASS, PASS_BTN_RECT, "Pass Turn (P)", pass_enabled, false);
    tree.button(
        NID_AI_STEP,
        AI_STEP_BTN_RECT,
        "AI Play Step",
        !doc.active_status().is_finished(),
        false,
    );
    tree.button(NID_DEMO, DEMO_BTN_RECT, "Load Tactical Showcase", true, false);
    tree.button(
        NID_RESIGN,
        RESIGN_BTN_RECT,
        "Resign Match",
        !doc.active_status().is_finished(),
        false,
    );

    // 5. Right Card 2: Candidate Move Buttons (up to 12 interactive)
    let cands = doc.candidate_moves();
    for (i, c) in cands.iter().enumerate().take(MAX_CANDIDATES) {
        let is_hint = doc
            .hint
            .as_ref()
            .map(|h| h.command == c.command)
            .unwrap_or(false);
        let lbl = format!("Move: {}", c.label);
        tree.button(
            NID_CAND_BASE + i as u32,
            layout::cand_btn_rect(i),
            &lbl,
            !doc.active_status().is_finished(),
            is_hint,
        );
    }

    // 6. Right Card 3: Move History Navigation + ScrollArea container + Visible Rows
    let h_len = doc.active_history().len();
    tree.button(
        NID_HIST_FIRST,
        HIST_FIRST_RECT,
        "History First",
        doc.history_scroll > 0,
        false,
    );
    tree.button(
        NID_HIST_PREV,
        HIST_PREV_RECT,
        "History Up",
        doc.history_scroll > 0,
        false,
    );
    tree.button(
        NID_HIST_NEXT,
        HIST_NEXT_RECT,
        "History Down",
        doc.history_scroll + VISIBLE_HISTORY_ROWS < h_len,
        false,
    );
    tree.button(
        NID_HIST_LAST,
        HIST_LAST_RECT,
        "History Latest",
        doc.history_scroll + VISIBLE_HISTORY_ROWS < h_len,
        false,
    );

    let hist_summary = format!("{h_len} moves (offset {})", doc.history_scroll);
    tree.push(
        NID_HIST_LIST,
        Role::ScrollArea,
        ST_VISIBLE | ST_ENABLED | ST_INTERACTIVE | CAP_SCROLL | CAP_ADJUST,
        HIST_LIST_RECT,
        "Move History List",
        &hist_summary,
    );

    let vis = doc.visible_history_slice();
    for (i, entry) in vis.iter().enumerate().take(VISIBLE_HISTORY_ROWS) {
        let tag = entry.player.short_tag(doc.active_game);
        let lbl = format!("#{} {} {}", entry.ply, tag, entry.notation);
        let is_latest = entry.ply as usize == h_len;
        tree.list_item_in(
            NID_HIST_ROW_BASE + i as u32,
            NID_HIST_LIST,
            layout::hist_row_rect(i),
            &lbl,
            &entry.detail,
            is_latest,
        );
    }

    // 7. Right Card 4: Command Input & SGF/JSON File I/O (6 interactive)
    tree.textbox(
        NID_CMD_INPUT,
        CMD_INPUT_RECT,
        "Move Command (play D5 / drop 4)",
        &doc.command_input,
        doc.focus == FocusField::CommandInput,
    );
    tree.button(NID_CMD_RUN, CMD_RUN_RECT, "Run Move Command", true, false);
    tree.button(
        NID_EXPORT_SGF,
        EXPORT_SGF_RECT,
        "Export Go SGF (/home/game.sgf)",
        true,
        false,
    );
    tree.button(
        NID_IMPORT_SGF,
        IMPORT_SGF_RECT,
        "Import Go SGF (/home/game.sgf)",
        true,
        false,
    );
    tree.button(NID_SAVE_JSON, SAVE_JSON_RECT, "Save .board.json", true, false);
    tree.button(NID_LOAD_JSON, LOAD_JSON_RECT, "Load .board.json", true, false);

    // 8. Right Card 5: Persistent Club Stats (2 interactive + 1 label)
    tree.button(NID_SAVE_STATS, SAVE_STATS_RECT, "Save Club Stats", true, false);
    tree.button(NID_RESET_STATS, RESET_STATS_RECT, "Reset Club Stats", true, false);
    let stats_line = doc.stats_summary_line();
    tree.label_val(NID_STATS_LABEL, STATS_LABEL_RECT, "Club W-L-D", &stats_line);

    // 9. Bottom Status Bar (1 label)
    let turn_tag = if doc.active_turn() == Player::P1 {
        doc.active_game.p1_name()
    } else {
        doc.active_game.p2_name()
    };
    let status_val = format!(
        "{} | {} | {}",
        doc.active_game.short_code(),
        turn_tag,
        doc.status
    );
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &status_val);

    tree
}

fn scroll_history_arg(doc: &mut BoardClubDoc, arg: &str) -> SemanticOutcome {
    let s = arg.trim();
    if s.is_empty() {
        return SemanticOutcome::Unsupported;
    }
    if s.eq_ignore_ascii_case("up") || s.eq_ignore_ascii_case("prev") || s.eq_ignore_ascii_case("page_up") {
        doc.history_prev();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("down") || s.eq_ignore_ascii_case("next") || s.eq_ignore_ascii_case("page_down") {
        doc.history_next();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("first") || s.eq_ignore_ascii_case("min") {
        doc.history_first();
        return SemanticOutcome::Ok;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("last") || s.eq_ignore_ascii_case("max") {
        doc.history_last();
        return SemanticOutcome::Ok;
    }
    let max_s = doc.max_history_scroll() as i32;
    if let Some(next) = parse_adjust_delta(s, doc.history_scroll as i32, 2, 0, max_s) {
        doc.set_history_scroll(next as usize);
        return SemanticOutcome::Ok;
    }
    SemanticOutcome::Unsupported
}

fn parse_bool_toggle(arg: &str, cur: bool) -> Option<bool> {
    let a = arg.trim();
    if a.is_empty() || a.eq_ignore_ascii_case("toggle") {
        Some(!cur)
    } else if a.eq_ignore_ascii_case("on") || a.eq_ignore_ascii_case("true") || a == "1" {
        Some(true)
    } else if a.eq_ignore_ascii_case("off") || a.eq_ignore_ascii_case("false") || a == "0" {
        Some(false)
    } else {
        None
    }
}

fn parse_col_filter(game: GameKind, arg: &str) -> Option<Option<u8>> {
    let a = arg.trim();
    if a.is_empty()
        || a.eq_ignore_ascii_case("clear")
        || a.eq_ignore_ascii_case("all")
        || a.eq_ignore_ascii_case("none")
    {
        return Some(None);
    }
    let max_col: u8 = match game {
        GameKind::Go => 8,
        GameKind::Othello | GameKind::Checkers => 7,
        GameKind::Connect4 => 6,
    };
    if let Ok(n) = a.parse::<u8>() {
        if n <= max_col {
            return Some(Some(n));
        }
        return None;
    }
    if a.len() == 1 {
        let ch = a.as_bytes()[0].to_ascii_uppercase();
        if game == GameKind::Go {
            if let Some(pos) = GO_COLS.iter().position(|&b| b == ch) {
                return Some(Some(pos as u8));
            }
        } else if (b'A'..=b'H').contains(&ch) {
            let idx = ch - b'A';
            if idx <= max_col {
                return Some(Some(idx));
            }
        }
    }
    None
}

fn exec_app_command(doc: &mut BoardClubDoc, fs: &mut dyn FsBackend, raw: &str) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    if verb_eq(verb, "help") {
        let mut list = String::from("Cmds: ");
        for (i, c) in COMMANDS.iter().enumerate() {
            if i > 0 {
                list.push_str(", ");
            }
            list.push_str(c.verb);
        }
        doc.status = list;
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "schema") {
        let s = schema_json(doc);
        doc.status = format!(
            "Schema v3: {} cmds, {}B (<=8KiB)",
            COMMANDS.len(),
            s.len()
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} | {}",
            doc.board_summary_value(),
            doc.difficulty.long_label(),
            doc.stats_summary_line()
        );
        return SemanticOutcome::Ok;
    }

    if verb_eq(verb, "game") || verb_eq(verb, "switch") {
        let target = parse_kv_arg(args, "kind")
            .or_else(|| parse_kv_arg(args, "game"))
            .unwrap_or(args)
            .trim();
        let Some(kind) = GameKind::from_id(target) else {
            return SemanticOutcome::Unsupported;
        };
        doc.switch_game(kind);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "difficulty") || verb_eq(verb, "diff") || verb_eq(verb, "mode") {
        let target = parse_kv_arg(args, "level")
            .or_else(|| parse_kv_arg(args, "mode"))
            .unwrap_or(args)
            .trim();
        let Some(d) = Difficulty::from_id(target) else {
            return SemanticOutcome::Unsupported;
        };
        doc.set_difficulty(d);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "candidate") || verb_eq(verb, "cand") {
        let idx_str = parse_kv_arg(args, "idx")
            .or_else(|| parse_kv_arg(args, "index"))
            .unwrap_or(args)
            .trim();
        let Ok(idx) = idx_str.parse::<usize>() else {
            return SemanticOutcome::Unsupported;
        };
        return if doc.invoke_candidate(idx, fs) {
            SemanticOutcome::Ok
        } else {
            SemanticOutcome::Unsupported
        };
    }
    if verb_eq(verb, "filter") {
        let target = parse_kv_arg(args, "col")
            .or_else(|| parse_kv_arg(args, "file"))
            .unwrap_or(args);
        let Some(parsed) = parse_col_filter(doc.active_game, target) else {
            return SemanticOutcome::Unsupported;
        };
        doc.selected_col_filter = parsed;
        doc.status = match parsed {
            Some(c) => format!("Filtered quick moves to column index {c}"),
            None => String::from("Cleared column filter - showing all tactical moves"),
        };
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "coords") {
        let val = parse_kv_arg(args, "state").unwrap_or(args);
        let Some(next) = parse_bool_toggle(val, doc.show_coords) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_coords = next;
        doc.status = format!(
            "Board coordinates: {}",
            if doc.show_coords { "ON" } else { "OFF" }
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "guides") {
        let val = parse_kv_arg(args, "state").unwrap_or(args);
        let Some(next) = parse_bool_toggle(val, doc.show_guides) else {
            return SemanticOutcome::Unsupported;
        };
        doc.show_guides = next;
        doc.status = format!(
            "Move/territory guides: {}",
            if doc.show_guides { "ON" } else { "OFF" }
        );
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "history") || verb_eq(verb, "hist") {
        let val = parse_kv_arg(args, "dir")
            .or_else(|| parse_kv_arg(args, "pos"))
            .unwrap_or(args);
        return scroll_history_arg(doc, val);
    }
    if verb_eq(verb, "sgf.export") || verb_eq(verb, "export_sgf") {
        return match doc.export_sgf_to_fs(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("SGF export failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "sgf.import") || verb_eq(verb, "import_sgf") {
        return match doc.import_sgf_from_fs(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("SGF import failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "save") || verb_eq(verb, "save_json") {
        return match doc.save_board_json_to_fs(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Save JSON failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "load") || verb_eq(verb, "load_json") {
        return match doc.load_board_json_from_fs(fs) {
            Ok(()) => SemanticOutcome::Ok,
            Err(e) => {
                doc.status = format!("Load JSON failed: {e}");
                SemanticOutcome::Unsupported
            }
        };
    }
    if verb_eq(verb, "stats.save") || verb_eq(verb, "save_stats") {
        doc.save_stats(fs);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "stats.reset") || verb_eq(verb, "reset_stats") {
        doc.reset_stats(fs);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "hint") {
        doc.compute_hint();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "ai") {
        doc.play_ai_step(fs);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "undo") {
        doc.undo();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "new") {
        doc.new_game();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "demo") || verb_eq(verb, "showcase") {
        doc.load_showcase_for_active();
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "resign") {
        doc.resign(fs);
        return SemanticOutcome::Ok;
    }
    if verb_eq(verb, "pass") {
        doc.pass_turn(fs);
        return SemanticOutcome::Ok;
    }

    // Fall back to direct game move parser (`play D5`, `drop 4`, `move B3 C4`, etc.)
    match doc.exec_board_command(raw, fs) {
        Ok(_) => SemanticOutcome::Ok,
        Err(e) => {
            doc.sem_log.log_error(0, NID_APP_CTL, "cmd.err", verb, &e);
            doc.status = format!("Command error: {e}");
            SemanticOutcome::Unsupported
        }
    }
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` (all 8 `SemanticAction` variants) directly
/// against `BoardClubDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut BoardClubDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        NID_APP_CTL => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                exec_app_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_TAB_BASE..NID_TAB_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.switch_game(GameKind::from_index((id - NID_TAB_BASE) as usize));
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_DIFF_BASE..NID_DIFF_BASE + 4).contains(&id) => match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                let idx = (id - NID_DIFF_BASE) as usize;
                doc.set_difficulty(Difficulty::ALL[idx]);
                SemanticOutcome::Ok
            }
            SemanticAction::Adjust(delta) => {
                let cur = doc.difficulty as i32;
                if let Some(next) = parse_adjust_delta(delta, cur, 1, 0, 3) {
                    doc.set_difficulty(Difficulty::ALL[next as usize]);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HINT if is_click => {
            doc.compute_hint();
            SemanticOutcome::Ok
        }
        NID_UNDO if is_click => {
            doc.undo();
            SemanticOutcome::Ok
        }
        NID_NEW_GAME if is_click => {
            doc.new_game();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_COORDS if is_toggle => {
            doc.toggle_coords();
            SemanticOutcome::Ok
        }
        NID_TOGGLE_GUIDES if is_toggle => {
            doc.toggle_guides();
            SemanticOutcome::Ok
        }
        NID_BOARD => match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                exec_app_command(doc, fs, cmd)
            }
            SemanticAction::Invoke => {
                // Invoking the board directly plays the top recommended candidate move
                if doc.invoke_candidate(0, fs) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Scroll(dir) => scroll_history_arg(doc, dir),
            SemanticAction::Adjust(arg) => {
                let max_col = match doc.active_game {
                    GameKind::Go => 8,
                    GameKind::Othello | GameKind::Checkers => 7,
                    GameKind::Connect4 => 6,
                };
                if arg.trim().eq_ignore_ascii_case("clear") || arg.trim().eq_ignore_ascii_case("none") {
                    doc.selected_col_filter = None;
                    doc.status = String::from("Cleared column filter");
                    return SemanticOutcome::Ok;
                }
                let cur = doc.selected_col_filter.map(|c| c as i32).unwrap_or(-1);
                if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, max_col) {
                    doc.selected_col_filter = Some(next as u8);
                    doc.status = format!("Column filter set to index {next}");
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        id if (NID_QUICK_BASE..NID_QUICK_BASE + QUICK_STRIP_COUNT as u32).contains(&id) && is_click => {
            doc.handle_quick_strip((id - NID_QUICK_BASE) as usize, fs);
            SemanticOutcome::Ok
        }
        NID_PASS if is_click => {
            doc.pass_turn(fs);
            SemanticOutcome::Ok
        }
        NID_AI_STEP if is_click => {
            doc.play_ai_step(fs);
            SemanticOutcome::Ok
        }
        NID_DEMO if is_click => {
            doc.load_showcase_for_active();
            SemanticOutcome::Ok
        }
        NID_RESIGN if is_click => {
            doc.resign(fs);
            SemanticOutcome::Ok
        }
        id if (NID_CAND_BASE..NID_CAND_BASE + MAX_CANDIDATES as u32).contains(&id) && is_click => {
            let idx = (id - NID_CAND_BASE) as usize;
            if doc.invoke_candidate(idx, fs) {
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_HIST_LIST => match action {
            SemanticAction::Scroll(dir) => scroll_history_arg(doc, dir),
            SemanticAction::Adjust(delta) => {
                let max_s = doc.max_history_scroll() as i32;
                if let Some(next) = parse_adjust_delta(delta, doc.history_scroll as i32, 2, 0, max_s) {
                    doc.set_history_scroll(next as usize);
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HIST_FIRST if is_click => {
            doc.history_first();
            SemanticOutcome::Ok
        }
        NID_HIST_PREV if is_click => {
            doc.history_prev();
            SemanticOutcome::Ok
        }
        NID_HIST_NEXT if is_click => {
            doc.history_next();
            SemanticOutcome::Ok
        }
        NID_HIST_LAST if is_click => {
            doc.history_last();
            SemanticOutcome::Ok
        }
        id if (NID_HIST_ROW_BASE..NID_HIST_ROW_BASE + VISIBLE_HISTORY_ROWS as u32).contains(&id) => {
            let idx = (id - NID_HIST_ROW_BASE) as usize;
            let vis = doc.visible_history_slice();
            let Some(entry) = vis.get(idx) else {
                return SemanticOutcome::NotFound;
            };
            match action {
                SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                    doc.status = format!("Move #{}: {} {}", entry.ply, entry.notation, entry.detail);
                    SemanticOutcome::Ok
                }
                _ => SemanticOutcome::Unsupported,
            }
        }
        NID_CMD_INPUT => match action {
            SemanticAction::SetValue(val) | SemanticAction::Command(val) => {
                doc.command_input = String::from(val.trim());
                doc.sem_log
                    .log_cmd(0, LogActor::Agent, 0, "cmd.input", "Move Command", val.trim());
                let res = exec_app_command(doc, fs, val);
                if res == SemanticOutcome::Ok {
                    doc.command_input.clear();
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus | SemanticAction::Invoke => {
                doc.focus = FocusField::CommandInput;
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMD_RUN if is_click => {
            let cmd = doc.command_input.clone();
            if cmd.trim().is_empty() {
                doc.compute_hint();
                return SemanticOutcome::Ok;
            }
            doc.sem_log
                .log_cmd(0, LogActor::Agent, 0, "cmd.run", "Move Command", cmd.trim());
            let res = exec_app_command(doc, fs, &cmd);
            if res == SemanticOutcome::Ok {
                doc.command_input.clear();
            }
            SemanticOutcome::Ok
        }
        NID_EXPORT_SGF if is_click => {
            if let Err(e) = doc.export_sgf_to_fs(fs) {
                doc.status = format!("SGF export failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_IMPORT_SGF if is_click => {
            if let Err(e) = doc.import_sgf_from_fs(fs) {
                doc.status = format!("SGF import failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_JSON if is_click => {
            if let Err(e) = doc.save_board_json_to_fs(fs) {
                doc.status = format!("Save JSON failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_LOAD_JSON if is_click => {
            if let Err(e) = doc.load_board_json_from_fs(fs) {
                doc.status = format!("Load JSON failed: {e}");
            }
            SemanticOutcome::Ok
        }
        NID_SAVE_STATS if is_click => {
            doc.save_stats(fs);
            SemanticOutcome::Ok
        }
        NID_RESET_STATS if is_click => {
            doc.reset_stats(fs);
            SemanticOutcome::Ok
        }
        NID_TURN_BANNER | NID_SCORE_P1 | NID_SCORE_P2 | NID_STATS_LABEL | NID_STATUS => {
            SemanticOutcome::Unsupported
        }
        _ => SemanticOutcome::NotFound,
    }
}
