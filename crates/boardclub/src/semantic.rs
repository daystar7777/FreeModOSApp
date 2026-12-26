//! BoardClub 4-in-1 — OS-Native Semantic UI tree builder & `OP_SEMANTIC_ACT` router.
//!
//! Guarantees:
//! - `<= 96` total nodes (`43..60` labeled interactive controls across all 4 games)
//! - Unique non-zero IDs, strictly in-bounds and pairwise non-overlapping `Rect`s
//! - Candidate-move buttons + direct LLM board move commands (`play D5`, `drop 3`, `move B3 C4`)

use alloc::{format, string::String};
use app_semantic::{SemanticAction, SemanticOutcome, SemanticTree};
use studio_io::FsBackend;

use crate::engine::BoardClubDoc;
use crate::go::GoAreaScore;
use crate::layout::{
    self, AI_STEP_BTN_RECT, BOARD_RECT, CMD_INPUT_RECT, CMD_RUN_RECT, COORDS_TOGGLE_RECT,
    DEMO_BTN_RECT, EXPORT_SGF_RECT, GUIDES_TOGGLE_RECT, HINT_BTN_RECT, HIST_FIRST_RECT,
    HIST_LAST_RECT, HIST_NEXT_RECT, HIST_PREV_RECT, IMPORT_SGF_RECT, LOAD_JSON_RECT,
    MAX_CANDIDATES, NEW_BTN_RECT, PASS_BTN_RECT, QUICK_STRIP_COUNT, RESIGN_BTN_RECT,
    RESET_STATS_RECT, SAVE_JSON_RECT, SAVE_STATS_RECT, SCORE_P1_RECT, SCORE_P2_RECT,
    STATS_LABEL_RECT, STATUS_RECT, TURN_BANNER_RECT, UNDO_BTN_RECT, VISIBLE_HISTORY_ROWS,
};
use crate::types::{Difficulty, FocusField, GameKind, Player};

// Stable unique non-zero semantic node IDs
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

/// Build the bounded (`<= 96` nodes, strictly non-overlapping) OS-Native Semantic Tree.
pub fn build_semantic_tree(doc: &BoardClubDoc) -> SemanticTree {
    let mut tree = SemanticTree::new();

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
    tree.button(NID_HINT, HINT_BTN_RECT, "Hint (H)", !doc.active_status().is_finished(), doc.hint.is_some());
    tree.button(NID_UNDO, UNDO_BTN_RECT, "Undo Move (U)", doc.can_undo(), false);
    tree.button(NID_NEW_GAME, NEW_BTN_RECT, "New Game (N)", true, false);

    // 2. Board Header & Primary Board Document (1 label + 3 interactive)
    let banner = doc.board_summary_value();
    tree.label_val(NID_TURN_BANNER, TURN_BANNER_RECT, doc.active_game.tab_label(), &banner);
    tree.checkbox(NID_TOGGLE_COORDS, COORDS_TOGGLE_RECT, "Show Board Coordinates", doc.show_coords, true);
    tree.checkbox(NID_TOGGLE_GUIDES, GUIDES_TOGGLE_RECT, "Show Move Guides", doc.show_guides, true);

    tree.document(
        NID_BOARD,
        BOARD_RECT,
        &format!("{} Board (Command: play D5 / drop 3)", doc.active_game.tab_label()),
        &banner,
        doc.focus == FocusField::None,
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
                format!("Area {} | Cap {}", GoAreaScore::format_half(sc.black_half), doc.go.black_captures),
                format!("Area {} | +6.5K | Cap {}", GoAreaScore::format_half(sc.white_half), doc.go.white_captures),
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
    tree.button(NID_AI_STEP, AI_STEP_BTN_RECT, "AI Play Step", !doc.active_status().is_finished(), false);
    tree.button(NID_DEMO, DEMO_BTN_RECT, "Load Tactical Showcase", true, false);
    tree.button(NID_RESIGN, RESIGN_BTN_RECT, "Resign Match", !doc.active_status().is_finished(), false);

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

    // 6. Right Card 3: Move History Navigation + Visible Rows (4..8 interactive)
    let h_len = doc.active_history().len();
    tree.button(NID_HIST_FIRST, HIST_FIRST_RECT, "History First", doc.history_scroll > 0, false);
    tree.button(NID_HIST_PREV, HIST_PREV_RECT, "History Up", doc.history_scroll > 0, false);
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

    let vis = doc.visible_history_slice();
    for (i, entry) in vis.iter().enumerate().take(VISIBLE_HISTORY_ROWS) {
        let tag = entry.player.short_tag(doc.active_game);
        let lbl = format!("#{} {} {}", entry.ply, tag, entry.notation);
        let is_latest = entry.ply as usize == h_len;
        tree.list_item(
            NID_HIST_ROW_BASE + i as u32,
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
    tree.button(NID_EXPORT_SGF, EXPORT_SGF_RECT, "Export Go SGF (/home/game.sgf)", true, false);
    tree.button(NID_IMPORT_SGF, IMPORT_SGF_RECT, "Import Go SGF (/home/game.sgf)", true, false);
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
    let status_val = format!("{} | {} | {}", doc.active_game.short_code(), turn_tag, doc.status);
    tree.label_val(NID_STATUS, STATUS_RECT, "Status", &status_val);

    tree
}

/// Dispatch an incoming `OP_SEMANTIC_ACT` directly against `BoardClubDoc` and `FsBackend`.
pub fn handle_semantic_act(
    doc: &mut BoardClubDoc,
    fs: &mut dyn FsBackend,
    node_id: u32,
    action: SemanticAction<'_>,
) -> SemanticOutcome {
    let is_click = matches!(action, SemanticAction::Invoke | SemanticAction::Select);
    let is_toggle = matches!(action, SemanticAction::Toggle | SemanticAction::Invoke);

    match node_id {
        id if (NID_TAB_BASE..NID_TAB_BASE + 4).contains(&id) && is_click => {
            doc.switch_game(GameKind::from_index((id - NID_TAB_BASE) as usize));
            SemanticOutcome::Ok
        }
        id if (NID_DIFF_BASE..NID_DIFF_BASE + 4).contains(&id) && is_click => {
            let idx = (id - NID_DIFF_BASE) as usize;
            doc.set_difficulty(Difficulty::ALL[idx]);
            SemanticOutcome::Ok
        }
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
            SemanticAction::SetValue(cmd) => match doc.exec_board_command(cmd, fs) {
                Ok(_) => SemanticOutcome::Ok,
                Err(e) => {
                    doc.status = format!("Move error: {e}");
                    SemanticOutcome::Unsupported
                }
            },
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
        id if (NID_HIST_ROW_BASE..NID_HIST_ROW_BASE + VISIBLE_HISTORY_ROWS as u32).contains(&id)
            && is_click =>
        {
            let idx = (id - NID_HIST_ROW_BASE) as usize;
            let vis = doc.visible_history_slice();
            if let Some(entry) = vis.get(idx) {
                doc.status = format!("Move #{}: {} {}", entry.ply, entry.notation, entry.detail);
                SemanticOutcome::Ok
            } else {
                SemanticOutcome::NotFound
            }
        }
        NID_CMD_INPUT => match action {
            SemanticAction::SetValue(val) => {
                doc.command_input = String::from(val.trim());
                match doc.exec_board_command(val, fs) {
                    Ok(_) => {
                        doc.command_input.clear();
                        SemanticOutcome::Ok
                    }
                    Err(e) => {
                        doc.status = format!("Command: {e}");
                        SemanticOutcome::Ok
                    }
                }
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
            match doc.exec_board_command(&cmd, fs) {
                Ok(_) => {
                    doc.command_input.clear();
                    SemanticOutcome::Ok
                }
                Err(e) => {
                    doc.status = format!("Command error: {e}");
                    SemanticOutcome::Ok
                }
            }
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
        _ => SemanticOutcome::NotFound,
    }
}
