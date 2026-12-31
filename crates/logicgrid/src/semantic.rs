//! LogicGrid 3-in-1 — OS-Native Semantic Control v3 tree builder, declarative command schema,
//! and `OP_SEMANTIC_ACT` router.
//!
//! Guarantees:
//! - Reserved `NID_APP_CTL` (`id=1`, `Role::Command`, `CAP_COMMAND | CAP_SET_VALUE`)
//! - Strictly `<= 96` nodes (`47` total nodes, `41` labeled interactive controls across all 3 games!)
//! - Unique non-zero IDs, strictly in-bounds and pairwise non-overlapping `Rect`s
//! - `Role::Canvas` Puzzle Board accepting direct move commands (`fill 3 4`, `mark 3 4`,
//!   `set 0 1 7`, `reveal 5 5`, `flag 2 3`, `chord 5 5`, `note 0 1 7`, `erase 0 1`),
//!   `Scroll` (cursor step), and `Adjust` (puzzle/difficulty cycle)
//! - Complete `COMMANDS` surface covering Nonogram, Sudoku, Minesweeper, Undo, Hint, Verify,
//!   Reset, Save/Load, Records, `help`, `schema`, and `status`.

use alloc::{format, string::String};
use app_semantic::{
    format_schema_json, parse_adjust_delta, parse_command_line, verb_eq, CommandSpec, LogActor,
    Role, SemanticAction, SemanticLogger, SemanticOutcome, SemanticTree, CAP_ADJUST, CAP_COMMAND,
    CAP_INVOKE, CAP_SCROLL, CAP_SET_VALUE, ST_ENABLED, ST_FOCUSED, ST_INTERACTIVE, ST_VISIBLE,
};
pub use app_semantic::NID_APP_CTL;
use studio_io::FsBackend;

use crate::engine::{now_ms, LogicGridDoc};
use crate::layout::{
    self, APP_CTL_RECT, BOARD_RECT, CHECK_BTN_RECT, CMD_INPUT_RECT, CMD_RUN_RECT, DPAD_ACT_RECT,
    DPAD_DOWN_RECT, DPAD_LEFT_RECT, DPAD_RIGHT_RECT, DPAD_UP_RECT, FILE_LABEL_RECT, HINT_BTN_RECT,
    HINT_INFO_RECT, LOAD_BTN_RECT, METRIC_LABEL_RECT, REC_LABEL_RECT, RESET_BTN_RECT,
    RESET_REC_RECT, SAVE_BTN_RECT, SAVE_REC_RECT, STAGE_BANNER_RECT, STAGE_TOGGLE_A_RECT,
    STAGE_TOGGLE_B_RECT, STATUS_RECT, UNDO_BTN_RECT,
};
use crate::minesweeper::MineDensity;
use crate::nonogram::{NONO_PRESETS, NONO_PUZZLE_COUNT};
use crate::sudoku::SudokuDiff;
use crate::types::{FocusField, GameKind, SESSION_PATH};

// Stable unique non-zero semantic node IDs (NID_APP_CTL = 1 reserved by app_semantic)
pub const NID_TAB_BASE: u32 = 10; // 10..=12 (Nonogram, Sudoku, Minesweeper)
pub const NID_UNDO: u32 = 13;
pub const NID_HINT: u32 = 14;
pub const NID_CHECK: u32 = 15;
pub const NID_RESET: u32 = 16;
pub const NID_SAVE: u32 = 17;
pub const NID_LOAD: u32 = 18;

pub const NID_STAGE_BANNER: u32 = 20;
pub const NID_STAGE_TOGGLE_A: u32 = 21;
pub const NID_STAGE_TOGGLE_B: u32 = 22;
pub const NID_BOARD: u32 = 23;

pub const NID_PRESET_BASE: u32 = 30; // 30..=35 (6 preset / tool buttons)
pub const NID_METRIC_LABEL: u32 = 36;

pub const NID_DPAD_UP: u32 = 40;
pub const NID_DPAD_LEFT: u32 = 41;
pub const NID_DPAD_ACT: u32 = 42;
pub const NID_DPAD_RIGHT: u32 = 43;
pub const NID_DPAD_DOWN: u32 = 44;
pub const NID_ACT_BASE: u32 = 45; // 45..=47 (3 contextual board actions)

pub const NID_DIGIT_BASE: u32 = 50; // 50..=58 (Digits 1..9), 59 (Erase / Clear)

pub const NID_CMD_INPUT: u32 = 60;
pub const NID_CMD_RUN: u32 = 61;
pub const NID_HINT_INFO: u32 = 62;
pub const NID_SAVE_REC: u32 = 63;
pub const NID_RESET_REC: u32 = 64;
pub const NID_REC_LABEL: u32 = 65;
pub const NID_FILE_LABEL: u32 = 66;
pub const NID_STATUS: u32 = 67;

/// Complete declarative Semantic Control v3 command catalog exposed on `NID_APP_CTL` (`id=1`).
pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        verb: "game",
        args: "<nonogram|sudoku|mines>",
        summary: "Switch active puzzle game studio",
    },
    CommandSpec {
        verb: "puzzle",
        args: "<0..5|next|prev>",
        summary: "Select curated 10x10 Nonogram puzzle",
    },
    CommandSpec {
        verb: "difficulty",
        args: "<easy|medium|hard|15|20|26>",
        summary: "Set Sudoku difficulty or Mine density",
    },
    CommandSpec {
        verb: "new",
        args: "[game] [preset|diff]",
        summary: "Start fresh puzzle or minefield",
    },
    CommandSpec {
        verb: "fill",
        args: "<col> <row>",
        summary: "Nonogram fill pixel at (col, row)",
    },
    CommandSpec {
        verb: "mark",
        args: "<col> <row>",
        summary: "Nonogram mark X at (col, row)",
    },
    CommandSpec {
        verb: "clear",
        args: "<col> <row>",
        summary: "Nonogram clear cell at (col, row)",
    },
    CommandSpec {
        verb: "custom",
        args: "",
        summary: "Toggle Nonogram custom solution edit",
    },
    CommandSpec {
        verb: "markx",
        args: "<on|off|toggle>",
        summary: "Toggle Nonogram LMB Mark-X mode",
    },
    CommandSpec {
        verb: "set",
        args: "<col> <row> <0..9>",
        summary: "Sudoku place digit (0 to erase)",
    },
    CommandSpec {
        verb: "note",
        args: "<col> <row> <1..9>",
        summary: "Sudoku toggle pencil-mark candidate",
    },
    CommandSpec {
        verb: "erase",
        args: "<col> <row>",
        summary: "Sudoku erase cell at (col, row)",
    },
    CommandSpec {
        verb: "notes",
        args: "<on|off|toggle>",
        summary: "Toggle Sudoku pencil notes mode",
    },
    CommandSpec {
        verb: "autonotes",
        args: "",
        summary: "Populate Sudoku candidate notes",
    },
    CommandSpec {
        verb: "clearnotes",
        args: "",
        summary: "Clear all Sudoku pencil notes",
    },
    CommandSpec {
        verb: "reveal",
        args: "<col> <row>",
        summary: "Minesweeper reveal tile (col, row)",
    },
    CommandSpec {
        verb: "flag",
        args: "<col> <row>",
        summary: "Minesweeper toggle flag (col, row)",
    },
    CommandSpec {
        verb: "chord",
        args: "<col> <row>",
        summary: "Minesweeper chord numbered tile",
    },
    CommandSpec {
        verb: "flagmode",
        args: "<on|off|toggle>",
        summary: "Toggle Minesweeper LMB flag mode",
    },
    CommandSpec {
        verb: "cursor",
        args: "<col row|up|down|left|right>",
        summary: "Move board cursor to coords or step",
    },
    CommandSpec {
        verb: "act",
        args: "[secondary]",
        summary: "Trigger primary/secondary cursor action",
    },
    CommandSpec {
        verb: "digit",
        args: "<0..9>",
        summary: "Press digit pad 1..9 or Erase 0",
    },
    CommandSpec {
        verb: "hint",
        args: "",
        summary: "Apply deterministic solver hint",
    },
    CommandSpec {
        verb: "verify",
        args: "",
        summary: "Check mistakes, conflicts, or flags",
    },
    CommandSpec {
        verb: "undo",
        args: "",
        summary: "Undo last move (24-level stack)",
    },
    CommandSpec {
        verb: "reset",
        args: "",
        summary: "Reset active puzzle board",
    },
    CommandSpec {
        verb: "save",
        args: "",
        summary: "Save 3-game session (.logicgrid.json)",
    },
    CommandSpec {
        verb: "load",
        args: "",
        summary: "Load 3-game session (.logicgrid.json)",
    },
    CommandSpec {
        verb: "records.save",
        args: "",
        summary: "Save persistent puzzle records",
    },
    CommandSpec {
        verb: "records.reset",
        args: "",
        summary: "Reset all persistent puzzle records",
    },
    CommandSpec {
        verb: "help",
        args: "",
        summary: "List available LogicGrid commands",
    },
    CommandSpec {
        verb: "schema",
        args: "",
        summary: "Report Semantic v3 schema summary",
    },
    CommandSpec {
        verb: "status",
        args: "",
        summary: "Refresh puzzle board & records status",
    },
];

/// Format compact Semantic Control v3 JSON schema (`<= 8 KiB`) for LogicGrid.
pub fn schema_json(doc: &LogicGridDoc) -> String {
    let tree = build_semantic_tree(doc);
    format_schema_json("logicgrid", env!("CARGO_PKG_VERSION"), COMMANDS, &tree)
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

/// Build the bounded (`47` nodes <= `96`, `41` interactive controls, strictly non-overlapping) Semantic v3 Tree.
pub fn build_semantic_tree(doc: &LogicGridDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`)
    let summary = doc.board_summary_value();
    let ctl_summary = format!("{} | {}", doc.active_game.tab_label(), summary);
    tree.app_control(APP_CTL_RECT, "LogicGrid Control", &ctl_summary);

    // 1. Top Studio Bar (9 interactive controls)
    for (i, kind) in GameKind::ALL.iter().copied().enumerate() {
        tree.tab(
            NID_TAB_BASE + i as u32,
            layout::game_tab_rect(i),
            kind.title(),
            doc.active_game == kind,
            false,
        );
    }
    tree.button(NID_UNDO, UNDO_BTN_RECT, "Undo (Ctrl+Z)", doc.can_undo(), false);
    tree.button(
        NID_HINT,
        HINT_BTN_RECT,
        "Hint (H)",
        !doc.active_outcome().is_finished(),
        false,
    );
    tree.button(NID_CHECK, CHECK_BTN_RECT, "Verify / Check (V)", true, false);
    tree.button(NID_RESET, RESET_BTN_RECT, "Reset Puzzle (R)", true, false);
    tree.button(NID_SAVE, SAVE_BTN_RECT, "Save (.logicgrid.json)", true, false);
    tree.button(NID_LOAD, LOAD_BTN_RECT, "Load (.logicgrid.json)", true, false);

    // 2. Stage Header & Primary Board Canvas (1 label + 3 interactive)
    tree.label_val(
        NID_STAGE_BANNER,
        STAGE_BANNER_RECT,
        doc.active_game.tab_label(),
        &summary,
    );

    match doc.active_game {
        GameKind::Nonogram => {
            tree.checkbox(
                NID_STAGE_TOGGLE_A,
                STAGE_TOGGLE_A_RECT,
                "Mark X Mode (X)",
                doc.nono.mark_x_mode,
                !doc.nono.editing_solution,
            );
            tree.checkbox(
                NID_STAGE_TOGGLE_B,
                STAGE_TOGGLE_B_RECT,
                "Custom Edit Solution",
                doc.nono.editing_solution,
                true,
            );
        }
        GameKind::Sudoku => {
            tree.checkbox(
                NID_STAGE_TOGGLE_A,
                STAGE_TOGGLE_A_RECT,
                "Pencil Notes (N)",
                doc.sudo.pencil_mode,
                true,
            );
            tree.button(
                NID_STAGE_TOGGLE_B,
                STAGE_TOGGLE_B_RECT,
                "Auto-Notes (A)",
                !doc.sudo.outcome.is_finished(),
                false,
            );
        }
        GameKind::Minesweeper => {
            tree.checkbox(
                NID_STAGE_TOGGLE_A,
                STAGE_TOGGLE_A_RECT,
                "Flag Mode (F)",
                doc.mines.flag_mode,
                true,
            );
            tree.button(
                NID_STAGE_TOGGLE_B,
                STAGE_TOGGLE_B_RECT,
                "Chord Cell (C)",
                !doc.mines.outcome.is_finished(),
                false,
            );
        }
    }

    let board_lbl = match doc.active_game {
        GameKind::Nonogram => "Nonogram Board (fill/mark/clear)",
        GameKind::Sudoku => "Sudoku Board (set/note/erase)",
        GameKind::Minesweeper => "Minesweeper Board (reveal/flag/chord)",
    };
    let mut board_st = ST_VISIBLE
        | ST_ENABLED
        | ST_INTERACTIVE
        | CAP_INVOKE
        | CAP_SET_VALUE
        | CAP_SCROLL
        | CAP_ADJUST
        | CAP_COMMAND;
    if doc.focus == FocusField::None {
        board_st |= ST_FOCUSED;
    }
    tree.push(
        NID_BOARD,
        Role::Canvas,
        board_st,
        BOARD_RECT,
        board_lbl,
        &summary,
    );

    // 3. Card 1: Presets / Difficulties (6 interactive + 1 label)
    for i in 0..6 {
        let (lbl, selected) = match doc.active_game {
            GameKind::Nonogram => {
                let p = &NONO_PRESETS[i];
                let solved = (doc.records.nonogram_mask & (1u32 << i)) != 0;
                let tag = if solved {
                    format!("Puzzle: {} [Done]", p.title)
                } else {
                    format!("Puzzle: {}", p.title)
                };
                (tag, !doc.nono.custom_mode && doc.nono.puzzle_idx == i)
            }
            GameKind::Sudoku => match i {
                0..=2 => {
                    let d = SudokuDiff::from_index(i);
                    (format!("Sudoku {}", d.label()), doc.sudo.diff == d)
                }
                3 => (String::from("Auto-Notes"), false),
                4 => (String::from("Clear Notes"), false),
                _ => (String::from("Reset Sudoku"), false),
            },
            GameKind::Minesweeper => match i {
                0..=2 => {
                    let d = MineDensity::from_index(i);
                    (format!("Minesweeper {}", d.label()), doc.mines.density == d)
                }
                3 => (String::from("Safe Hint"), false),
                4 => (String::from("Chord Cursor"), false),
                _ => (String::from("New Minefield"), false),
            },
        };
        tree.button(
            NID_PRESET_BASE + i as u32,
            layout::preset_btn_rect(i),
            &lbl,
            true,
            selected,
        );
    }
    tree.label_val(
        NID_METRIC_LABEL,
        METRIC_LABEL_RECT,
        "Metrics",
        &doc.metric_summary(),
    );

    // 4. Card 2: Cursor D-Pad + 3 Contextual Actions (8 interactive)
    tree.button(NID_DPAD_UP, DPAD_UP_RECT, "Cursor Up", true, false);
    tree.button(NID_DPAD_LEFT, DPAD_LEFT_RECT, "Cursor Left", true, false);
    let act_center_lbl = match doc.active_game {
        GameKind::Nonogram => "Toggle Cursor Cell",
        GameKind::Sudoku => "Toggle Pencil Notes",
        GameKind::Minesweeper => "Act on Cursor Tile",
    };
    tree.button(NID_DPAD_ACT, DPAD_ACT_RECT, act_center_lbl, true, false);
    tree.button(NID_DPAD_RIGHT, DPAD_RIGHT_RECT, "Cursor Right", true, false);
    tree.button(NID_DPAD_DOWN, DPAD_DOWN_RECT, "Cursor Down", true, false);

    let act_labels: [&str; 3] = match doc.active_game {
        GameKind::Nonogram => ["Fill Cell (Space)", "Mark X Cell (X)", "Clear Cell (Del)"],
        GameKind::Sudoku => ["Erase Cell (Del)", "Auto-Notes (A)", "Verify Board (V)"],
        GameKind::Minesweeper => ["Reveal Tile (Space)", "Toggle Flag (F)", "Chord Tile (C)"],
    };
    for (i, &lbl) in act_labels.iter().enumerate() {
        tree.button(NID_ACT_BASE + i as u32, layout::act_btn_rect(i), lbl, true, false);
    }

    // 5. Card 3: Semantic Digit Pad 1..9 + Erase (10 interactive)
    for d in 1u8..=9 {
        let idx = (d - 1) as usize;
        let lbl = match doc.active_game {
            GameKind::Sudoku => {
                if doc.sudo.pencil_mode {
                    format!("Note Digit {d}")
                } else {
                    format!("Digit {d}")
                }
            }
            GameKind::Nonogram => format!("Digit {d} (Jump Col {})", idx),
            GameKind::Minesweeper => format!("Digit {d} (Jump Col {})", idx),
        };
        let done = doc.active_game == GameKind::Sudoku && doc.sudo.digit_count(d) >= 9;
        tree.button(
            NID_DIGIT_BASE + idx as u32,
            layout::digit_btn_rect(idx),
            &lbl,
            true,
            done,
        );
    }
    let erase_lbl = match doc.active_game {
        GameKind::Sudoku => "Erase Cell",
        GameKind::Nonogram => "Clear Cell",
        GameKind::Minesweeper => "Flag Cell",
    };
    tree.button(
        NID_DIGIT_BASE + 9,
        layout::digit_btn_rect(9),
        erase_lbl,
        true,
        false,
    );

    // 6. Card 4: Command Input, Hint Info, Records & Session File (4 interactive + 3 labels)
    tree.textbox(
        NID_CMD_INPUT,
        CMD_INPUT_RECT,
        "Move Command",
        &doc.command_input,
        doc.focus == FocusField::CommandInput,
    );
    tree.button(NID_CMD_RUN, CMD_RUN_RECT, "Run Move Command", true, false);
    tree.label_val(NID_HINT_INFO, HINT_INFO_RECT, "Tip", &doc.hint_info);
    tree.button(NID_SAVE_REC, SAVE_REC_RECT, "Save Records", true, false);
    tree.button(NID_RESET_REC, RESET_REC_RECT, "Reset Records", true, false);
    tree.label_val(
        NID_REC_LABEL,
        REC_LABEL_RECT,
        "Puzzle Records",
        &doc.records.summary_line(),
    );
    tree.label_val(NID_FILE_LABEL, FILE_LABEL_RECT, "Session File", SESSION_PATH);

    // 7. Status Bar (1 label)
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &doc.status);

    tree
}

fn apply_board_scroll(doc: &mut LogicGridDoc, arg: &str) -> bool {
    let s = arg.trim();
    if s.is_empty() {
        return false;
    }
    let (w, h) = doc.active_game.grid_dims();
    if s.eq_ignore_ascii_case("up") {
        doc.move_cursor(0, -1);
        return true;
    }
    if s.eq_ignore_ascii_case("down") {
        doc.move_cursor(0, 1);
        return true;
    }
    if s.eq_ignore_ascii_case("left") {
        doc.move_cursor(-1, 0);
        return true;
    }
    if s.eq_ignore_ascii_case("right") {
        doc.move_cursor(1, 0);
        return true;
    }
    if s.eq_ignore_ascii_case("top") || s.eq_ignore_ascii_case("start") {
        doc.set_cursor(0, 0);
        return true;
    }
    if s.eq_ignore_ascii_case("bottom") || s.eq_ignore_ascii_case("end") {
        doc.set_cursor(w - 1, h - 1);
        return true;
    }
    let (c, r) = doc.cursor();
    if let Some(nr) = parse_adjust_delta(s, r as i32, 1, 0, (h - 1) as i32) {
        doc.set_cursor(c, nr as usize);
        return true;
    }
    false
}

fn apply_board_adjust(doc: &mut LogicGridDoc, arg: &str) -> bool {
    match doc.active_game {
        GameKind::Nonogram => {
            let cur = doc.nono.puzzle_idx as i32;
            if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, (NONO_PUZZLE_COUNT - 1) as i32) {
                doc.select_nono_preset(next as usize);
                true
            } else {
                false
            }
        }
        GameKind::Sudoku => {
            let cur = doc.sudo.diff as i32;
            if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 2) {
                doc.select_sudoku_diff(SudokuDiff::from_index(next as usize));
                true
            } else {
                false
            }
        }
        GameKind::Minesweeper => {
            let cur = doc.mines.density as i32;
            if let Some(next) = parse_adjust_delta(arg, cur, 1, 0, 2) {
                doc.select_mine_density(MineDensity::from_index(next as usize));
                true
            } else {
                false
            }
        }
    }
}

fn apply_bool_toggle(flag: &mut bool, arg: &str) -> bool {
    let s = arg.trim();
    if s.is_empty() || s.eq_ignore_ascii_case("toggle") {
        *flag = !*flag;
        true
    } else if s.eq_ignore_ascii_case("on") || s == "1" || s.eq_ignore_ascii_case("true") {
        *flag = true;
        true
    } else if s.eq_ignore_ascii_case("off") || s == "0" || s.eq_ignore_ascii_case("false") {
        *flag = false;
        true
    } else {
        false
    }
}

fn apply_difficulty(doc: &mut LogicGridDoc, arg: &str) -> bool {
    match arg.trim().to_ascii_lowercase().as_str() {
        "easy" => {
            doc.select_sudoku_diff(SudokuDiff::Easy);
            true
        }
        "medium" | "med" => {
            doc.select_sudoku_diff(SudokuDiff::Medium);
            true
        }
        "hard" => {
            doc.select_sudoku_diff(SudokuDiff::Hard);
            true
        }
        "15" | "mines15" | "calm" => {
            doc.select_mine_density(MineDensity::Mines15);
            true
        }
        "20" | "mines20" | "standard" => {
            doc.select_mine_density(MineDensity::Mines20);
            true
        }
        "26" | "mines26" | "expert" => {
            doc.select_mine_density(MineDensity::Mines26);
            true
        }
        _ => false,
    }
}

/// Execute a declarative Semantic Control v3 command on `NID_APP_CTL` (`id=1`).
pub fn execute_app_command(
    doc: &mut LogicGridDoc,
    fs: &mut dyn FsBackend,
    raw: &str,
) -> SemanticOutcome {
    let (verb, args) = parse_command_line(raw);
    if verb.is_empty() {
        return SemanticOutcome::Unsupported;
    }

    let ok = if verb_eq(verb, "puzzle") {
        let tok = args.trim();
        if tok.eq_ignore_ascii_case("next") {
            let next = (doc.nono.puzzle_idx + 1) % NONO_PUZZLE_COUNT;
            doc.select_nono_preset(next);
            true
        } else if tok.eq_ignore_ascii_case("prev") {
            let prev = (doc.nono.puzzle_idx + NONO_PUZZLE_COUNT - 1) % NONO_PUZZLE_COUNT;
            doc.select_nono_preset(prev);
            true
        } else if let Ok(idx) = tok.parse::<usize>() {
            if idx < NONO_PUZZLE_COUNT {
                doc.select_nono_preset(idx);
                true
            } else {
                false
            }
        } else {
            false
        }
    } else if verb_eq(verb, "difficulty") || verb_eq(verb, "diff") {
        apply_difficulty(doc, args)
    } else if verb_eq(verb, "new") {
        let (first, rest) = parse_command_line(args);
        if first.is_empty() {
            doc.reset_active();
            true
        } else {
            match first.to_ascii_lowercase().as_str() {
                "nonogram" | "picross" | "nono" => {
                    if rest.is_empty() {
                        doc.select_nono_preset(doc.nono.puzzle_idx);
                        true
                    } else if let Ok(idx) = rest.parse::<usize>() {
                        if idx < NONO_PUZZLE_COUNT {
                            doc.select_nono_preset(idx);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                }
                "sudoku" | "sudo" => {
                    if rest.is_empty() {
                        doc.select_sudoku_diff(doc.sudo.diff);
                        true
                    } else {
                        apply_difficulty(doc, rest)
                    }
                }
                "mines" | "minesweeper" | "mine" => {
                    if rest.is_empty() {
                        doc.select_mine_density(doc.mines.density);
                        true
                    } else {
                        apply_difficulty(doc, rest)
                    }
                }
                _ => apply_difficulty(doc, first),
            }
        }
    } else if verb_eq(verb, "markx") {
        let ok = apply_bool_toggle(&mut doc.nono.mark_x_mode, args);
        if ok {
            doc.active_game = GameKind::Nonogram;
            doc.status = format!(
                "Nonogram LMB mode: {}",
                if doc.nono.mark_x_mode { "Mark X" } else { "Fill Pixel" }
            );
        }
        ok
    } else if verb_eq(verb, "notes") {
        let ok = apply_bool_toggle(&mut doc.sudo.pencil_mode, args);
        if ok {
            doc.active_game = GameKind::Sudoku;
            doc.status = format!(
                "Sudoku Pencil Notes: {}",
                if doc.sudo.pencil_mode { "ON" } else { "OFF" }
            );
        }
        ok
    } else if verb_eq(verb, "clearnotes") {
        doc.active_game = GameKind::Sudoku;
        doc.sudo_clear_notes();
        true
    } else if verb_eq(verb, "flagmode") {
        let ok = apply_bool_toggle(&mut doc.mines.flag_mode, args);
        if ok {
            doc.active_game = GameKind::Minesweeper;
            doc.status = format!(
                "Minesweeper LMB mode: {}",
                if doc.mines.flag_mode { "Toggle Flag" } else { "Reveal / Chord" }
            );
        }
        ok
    } else if verb_eq(verb, "cursor") {
        if apply_board_scroll(doc, args) {
            let (c, r) = doc.cursor();
            doc.status = format!("Cursor moved to ({c},{r})");
            true
        } else {
            doc.exec_command(raw, fs).is_ok()
        }
    } else if verb_eq(verb, "act") {
        let secondary = args.trim().eq_ignore_ascii_case("secondary")
            || args.trim().eq_ignore_ascii_case("right");
        if !args.trim().is_empty()
            && !secondary
            && !args.trim().eq_ignore_ascii_case("primary")
            && !args.trim().eq_ignore_ascii_case("left")
        {
            false
        } else {
            doc.act_on_cursor(secondary, fs);
            true
        }
    } else if verb_eq(verb, "digit") {
        if let Ok(d) = args.trim().parse::<u8>() {
            if d <= 9 {
                doc.press_digit_pad(d, fs);
                true
            } else {
                false
            }
        } else {
            false
        }
    } else if verb_eq(verb, "save") {
        if let Err(e) = doc.save_session(fs) {
            doc.status = format!("Save failed: {e}");
        }
        true
    } else if verb_eq(verb, "load") {
        if let Err(e) = doc.load_session(fs) {
            doc.status = format!("Load failed: {e}");
        }
        true
    } else if verb_eq(verb, "records.save") {
        doc.save_records(fs);
        true
    } else if verb_eq(verb, "records.reset") {
        doc.reset_records(fs);
        true
    } else if verb_eq(verb, "help") {
        doc.status = format!(
            "Commands ({}): game, puzzle, difficulty, new, fill, mark, clear, custom, set, note, erase, notes, autonotes, clearnotes, reveal, flag, chord, flagmode, cursor, act, digit, hint, verify, undo, reset, save, load, status, schema",
            COMMANDS.len()
        );
        true
    } else if verb_eq(verb, "schema") {
        let js = schema_json(doc);
        doc.status = format!(
            "Schema v3: logicgrid v{} | {} cmds | {} B JSON",
            env!("CARGO_PKG_VERSION"),
            COMMANDS.len(),
            js.len()
        );
        true
    } else if verb_eq(verb, "status") {
        doc.status = format!(
            "{} | {} | {}",
            doc.board_summary_value(),
            doc.metric_summary(),
            doc.records.summary_line()
        );
        true
    } else {
        doc.exec_command(raw, fs).is_ok()
    };

    if ok {
        doc.sem_log
            .log_cmd(now_ms(), LogActor::Agent, 0, verb, "logicgrid", args);
        SemanticOutcome::Ok
    } else {
        SemanticOutcome::Unsupported
    }
}

/// Route an OS-Native `OP_SEMANTIC_ACT` command directly to `LogicGridDoc`.
/// Handles ALL 8 `SemanticAction` variants (`Invoke`, `SetValue`, `Toggle`, `Select`,
/// `Focus`, `Scroll`, `Adjust`, `Command`).
pub fn handle_semantic_act(
    doc: &mut LogicGridDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    // 0. Root Command/Action Controller (`NID_APP_CTL = 1`, Command + SetValue fallback)
    if node_id == NID_APP_CTL {
        return match action {
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                execute_app_command(doc, fs, cmd)
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 1. Game Tabs
    if (NID_TAB_BASE..NID_TAB_BASE + 3).contains(&node_id) {
        let idx = (node_id - NID_TAB_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select | SemanticAction::Focus => {
                doc.switch_game(GameKind::from_index(idx));
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 2. Presets (6 buttons)
    if (NID_PRESET_BASE..NID_PRESET_BASE + 6).contains(&node_id) {
        let idx = (node_id - NID_PRESET_BASE) as usize;
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.trigger_preset_slot(idx, fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 3. Contextual Board Actions (3 buttons)
    if (NID_ACT_BASE..NID_ACT_BASE + 3).contains(&node_id) {
        let slot = (node_id - NID_ACT_BASE) as usize;
        return match action {
            SemanticAction::Invoke => {
                doc.trigger_card2_action(slot, fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    // 4. Semantic Digit Pad 1..9 + Erase (10 buttons)
    if (NID_DIGIT_BASE..NID_DIGIT_BASE + 10).contains(&node_id) {
        let idx = (node_id - NID_DIGIT_BASE) as usize;
        let digit = if idx < 9 { (idx + 1) as u8 } else { 0 };
        return match action {
            SemanticAction::Invoke | SemanticAction::Select => {
                doc.press_digit_pad(digit, fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_HINT => match action {
            SemanticAction::Invoke => {
                doc.apply_hint(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHECK => match action {
            SemanticAction::Invoke => {
                doc.verify_board();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET => match action {
            SemanticAction::Invoke => {
                doc.reset_active();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_session(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_session(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_STAGE_TOGGLE_A => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_stage_a();
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_STAGE_TOGGLE_B => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.trigger_stage_b(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_BOARD => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Invoke => {
                doc.act_on_cursor(false, fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Command(cmd) | SemanticAction::SetValue(cmd) => {
                match doc.exec_command(cmd, fs) {
                    Ok(_) => SemanticOutcome::Ok,
                    Err(_) => execute_app_command(doc, fs, cmd),
                }
            }
            SemanticAction::Scroll(arg) => {
                if apply_board_scroll(doc, arg) {
                    let (c, r) = doc.cursor();
                    doc.status = format!("Cursor moved to ({c},{r})");
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            SemanticAction::Adjust(arg) => {
                if apply_board_adjust(doc, arg) {
                    SemanticOutcome::Ok
                } else {
                    SemanticOutcome::Unsupported
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_UP => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(0, -1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_LEFT => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(-1, 0);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_ACT => match action {
            SemanticAction::Invoke => {
                doc.act_on_cursor(false, fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_RIGHT => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(1, 0);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_DOWN => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(0, 1);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMD_INPUT => match action {
            SemanticAction::Focus => {
                doc.focus = FocusField::CommandInput;
                SemanticOutcome::Ok
            }
            SemanticAction::SetValue(text) => {
                doc.command_input = String::from(text);
                match doc.exec_command(text, fs) {
                    Ok(_) => {
                        doc.command_input.clear();
                        doc.focus = FocusField::None;
                        SemanticOutcome::Ok
                    }
                    Err(e) => {
                        doc.status = format!("Cmd error: {e}");
                        SemanticOutcome::Ok
                    }
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CMD_RUN => match action {
            SemanticAction::Invoke => {
                let cmd = doc.command_input.clone();
                if cmd.trim().is_empty() {
                    doc.apply_hint(fs);
                } else {
                    match doc.exec_command(&cmd, fs) {
                        Ok(_) => doc.command_input.clear(),
                        Err(e) => doc.status = format!("Cmd error: {e}"),
                    }
                }
                doc.focus = FocusField::None;
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_REC => match action {
            SemanticAction::Invoke => {
                doc.save_records(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_REC => match action {
            SemanticAction::Invoke => {
                doc.reset_records(fs);
                SemanticOutcome::Ok
            }
            SemanticAction::Focus => SemanticOutcome::Ok,
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
