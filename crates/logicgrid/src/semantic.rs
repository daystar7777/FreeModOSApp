//! LogicGrid 3-in-1 — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//!
//! Guarantees:
//! - Strictly `<= 96` nodes (`46` total nodes, `40` labeled interactive controls across all 3 games!)
//! - Unique non-zero IDs, strictly in-bounds and pairwise non-overlapping `Rect`s
//! - `Role::Document` Puzzle Board accepting direct move commands (`fill 3 4`, `mark 3 4`,
//!   `set 0 1 7`, `reveal 5 5`, `flag 2 3`, `chord 5 5`, `note 0 1 7`, `erase 0 1`, etc.)
//! - Semantic digit pad `1..9` + Erase, cursor arrows, `Hint`, `Verify`, `Undo`, `Pencil Notes` toggle.

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::LogicGridDoc;
use crate::layout::{
    self, BOARD_RECT, CHECK_BTN_RECT, CMD_INPUT_RECT, CMD_RUN_RECT, DPAD_ACT_RECT, DPAD_DOWN_RECT,
    DPAD_LEFT_RECT, DPAD_RIGHT_RECT, DPAD_UP_RECT, FILE_LABEL_RECT, HINT_BTN_RECT, HINT_INFO_RECT,
    LOAD_BTN_RECT, METRIC_LABEL_RECT, REC_LABEL_RECT, RESET_BTN_RECT, RESET_REC_RECT,
    SAVE_BTN_RECT, SAVE_REC_RECT, STAGE_BANNER_RECT, STAGE_TOGGLE_A_RECT, STAGE_TOGGLE_B_RECT,
    STATUS_RECT, UNDO_BTN_RECT,
};
use crate::minesweeper::MineDensity;
use crate::nonogram::NONO_PRESETS;
use crate::sudoku::SudokuDiff;
use crate::types::{FocusField, GameKind, SESSION_PATH};

// Stable unique non-zero semantic node IDs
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

/// Build the bounded (`46` nodes <= `96`, `40` interactive controls, strictly non-overlapping) Semantic Tree.
pub fn build_semantic_tree(doc: &LogicGridDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
    tree.button(NID_HINT, HINT_BTN_RECT, "Hint (H)", !doc.active_outcome().is_finished(), false);
    tree.button(NID_CHECK, CHECK_BTN_RECT, "Verify / Check (V)", true, false);
    tree.button(NID_RESET, RESET_BTN_RECT, "Reset Puzzle (R)", true, false);
    tree.button(NID_SAVE, SAVE_BTN_RECT, "Save (.logicgrid.json)", true, false);
    tree.button(NID_LOAD, LOAD_BTN_RECT, "Load (.logicgrid.json)", true, false);

    // 2. Stage Header & Primary Board Document (1 label + 3 interactive)
    let summary = doc.board_summary_value();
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
        GameKind::Nonogram => "Nonogram Board (Cmd: fill 3 4 / mark 3 4 / clear 3 4)",
        GameKind::Sudoku => "Sudoku Board (Cmd: set 0 1 7 / note 0 1 7 / erase 0 1)",
        GameKind::Minesweeper => "Minesweeper Board (Cmd: reveal 5 5 / flag 2 3 / chord 5 5)",
    };
    tree.document(
        NID_BOARD,
        BOARD_RECT,
        board_lbl,
        &summary,
        doc.focus == FocusField::None,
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

/// Route an OS-Native `OP_SEMANTIC_ACT` command directly to `LogicGridDoc`.
pub fn handle_semantic_act(
    doc: &mut LogicGridDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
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
            _ => SemanticOutcome::Unsupported,
        };
    }

    match node_id {
        NID_UNDO => match action {
            SemanticAction::Invoke => {
                doc.undo();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_HINT => match action {
            SemanticAction::Invoke => {
                doc.apply_hint(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_CHECK => match action {
            SemanticAction::Invoke => {
                doc.verify_board();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET => match action {
            SemanticAction::Invoke => {
                doc.reset_active();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.save_session(fs) {
                    doc.status = format!("Save failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_LOAD => match action {
            SemanticAction::Invoke => {
                if let Err(e) = doc.load_session(fs) {
                    doc.status = format!("Load failed: {e}");
                }
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STAGE_TOGGLE_A => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.toggle_stage_a();
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_STAGE_TOGGLE_B => match action {
            SemanticAction::Invoke | SemanticAction::Toggle => {
                doc.trigger_stage_b(fs);
                SemanticOutcome::Ok
            }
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
            SemanticAction::SetValue(cmd) => {
                match doc.exec_command(cmd, fs) {
                    Ok(_) => SemanticOutcome::Ok,
                    Err(e) => {
                        doc.status = format!("Board command error: {e}");
                        SemanticOutcome::Unsupported
                    }
                }
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_UP => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(0, -1);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_LEFT => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(-1, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_ACT => match action {
            SemanticAction::Invoke => {
                doc.act_on_cursor(false, fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_RIGHT => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(1, 0);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_DPAD_DOWN => match action {
            SemanticAction::Invoke => {
                doc.move_cursor(0, 1);
                SemanticOutcome::Ok
            }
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
            _ => SemanticOutcome::Unsupported,
        },
        NID_SAVE_REC => match action {
            SemanticAction::Invoke => {
                doc.save_records(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        NID_RESET_REC => match action {
            SemanticAction::Invoke => {
                doc.reset_records(fs);
                SemanticOutcome::Ok
            }
            _ => SemanticOutcome::Unsupported,
        },
        _ => SemanticOutcome::NotFound,
    }
}
